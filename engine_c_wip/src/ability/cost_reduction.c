/* cost_reduction.c — play-cost reduction and CSV/group matchers
   Split from cost.c (R3). Behaviour-preserving extraction. */

#include "rabuka_internal.h"
#include "cost_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* ── CSV splitter ── */
int rb_cost_split_csv(const char *s, char out[][64], int max) {
    if (!s || !*s) return 0;
    int n = 0;
    const char *p = s;
    while (*p && n < max) {
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        if (len >= 64) len = 63;
        memcpy(out[n], p, len);
        out[n][len] = '\0';
        n++;
        if (!comma) break;
        p = comma + 1;
    }
    return n;
}

/* ── group / character matchers ── */
int rb_cost_card_matches_any_group(int card_id, const char *group_csv) {
    if (!group_csv || !*group_csv) return 1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if (!groups) return 0;
#else
    char groups[16][64];
#endif
    int ng = rb_cost_split_csv(group_csv, groups, 16);
    for (int i = 0; i < ng; i++)
        if (rb_card_matches_group_str(card_id, groups[i])) return 1;
    return 0;
}
int rb_cost_card_matches_any_character(int card_id, const char *chars_csv) {
    if (!chars_csv || !*chars_csv) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, chars, 16, 64);
    if (!chars) return 0;
#else
    char chars[16][64];
#endif
    int nc = rb_cost_split_csv(chars_csv, chars, 16);
    const char *names[16];
    for (int i = 0; i < nc; i++) names[i] = chars[i];
    return rb_card_matches_characters(card_id, names, nc);
}

/* ── group_names: ONE entry, not the whole CSV ─────────────────────────────
 *
 * `rb_cost_card_matches_any_group` above is the twin of Rust's `rb_cost_card_matches_any_group`
 * (util.rs:799) and is correct only where the Rust source spells that call out.
 * The other shape in this file reads `AbilityEffect::group_name()` (core/card.rs
 * :2462 = `group_names.first()`) — ONE name, never the joined list. The C
 * bytecode decoder flattens the Rust `Vec<String>` into a single comma-joined
 * extra, so handing that whole string to `rb_card_matches_group_str` compares
 * "lilywhite,μ's" as one exact token and admits nothing.
 *
 * util.c already carries `rb_group_name_first` / `rb_effect_group_name` /
 * `rb_card_matches_effect_group` for this, but all three are `static` and are
 * NOT declared in include/rabuka.h, so this file carries a local twin rather
 * than editing a file this change does not own. */
const char *rb_cost_group_name_first(const char *group_names, char *buf, size_t bufsz) {
    if (!group_names || !*group_names) return NULL;
    const char *comma = strchr(group_names, ',');
    size_t len = comma ? (size_t)(comma - group_names) : strlen(group_names);
    if (!buf || bufsz == 0) return group_names;
    if (len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_names, len);
    buf[len] = '\0';
    return buf;
}

/* Pass when the effect names no group, else match `group_names.first()`. */
int rb_cost_card_matches_group_name_first(int card_id, const char *group_names) {
    char buf[128];
    const char *g = rb_cost_group_name_first(group_names, buf, sizeof buf);
    if (!g || !*g) return 1;
    return rb_card_matches_group_str(card_id, g);
}


/* ════════════════════════════════════════════════════════════════════
   Play-cost reduction (mirrors engine/src/ability/util.rs
   compute_play_cost / calculate_play_cost_reduction / scan_abilities_for_
   cost_reduction / per_unit_cost_reduction / play_cost_reduction_matches).
   ════════════════════════════════════════════════════════════════════ */

/* Rule 9.6.2.3.2: cost-modifying effects are applied on top of the printed
   cost to determine the total cost of playing the card (multiple reductions
   may be applied in any order). */

static const AbilityEffect *cr_find_modify_cost(const AbilityEffect *e,
                                                const char *op, const char *loc) {
    if (!e) return NULL;
    if (rb_effect_action_type(e) == RB_ACTION_MODIFY_COST) {
        const char *eop = rbe_operation_str(e);
        const char *eloc = rbe_location_str(e);
        if ((!op || (eop && !strcmp(eop, op))) &&
            (!loc || (eloc && !strcmp(eloc, loc))))
            return e;
    }
    if (rb_effect_action_str(e) && rb_cost_is_sequential(e)) {
        for (int i = 0; i < e->n_child; i++) {
            const AbilityEffect *f = cr_find_modify_cost(e->child[i], op, loc);
            if (f) return f;
        }
    }
    return NULL;
}

/* util/cost.rs:438-443 (`ctx.allows(effect)`) -- the aura's own condition is
   evaluated for the card whose text is being scanned, never skipped. Without
   this a condition-gated self-reduction (PL!N-pb1-008-P＋ 「ウェイト状態の
   『虹ヶ咲』のメンバーがいるかぎり、手札にあるこのメンバーカードのコストは
   2減る」) discounted the play unconditionally: the Q206 negative arm (no
   waited Emma on stage, 15 energy against cost 17) became playable. */
static int cr_condition_allows(const GameState *g, int actor, int host_cid,
                               const AbilityEffect *e) {
    if (!e || !e->condition) return 1;
    return rb_eval_condition_for_host(g, actor, host_cid, e->condition);
}

static int cr_reduction_matches(const GameState *g, int actor,
                                const AbilityEffect *e, int card_id, const Card *card) {
    if (!cr_condition_allows(g, actor, card_id, e)) return 0;
    /* util.rs:193-200 play_cost_reduction_matches — `gn.first()` gates the
       single group name. Whole-CSV compare admitted no card at all. */
    const char *gn = rbe_group_names_str(e);
    if (gn && !rb_cost_card_matches_group_name_first(card_id, gn)) return 0;
    if (rbe_cost_limit_has(e) && card->cost != rbe_cost_limit_int(e)) return 0;
    if (!rb_cost_threshold_met(card, e)) return 0;
    const char *ct = rb_cost_card_type_any(e);
    if (ct && !rb_effect_card_type_is(ct, RB_ECT_MEMBER_CARD)) return 0;
    const char *af = rbe_ability_filter_str(e);
    if (af && !strcmp(af, "no_ability") && rb_card_num_abilities((uint32_t)card_id) > 0)
        return 0;
    return 1;
}

/* cr_per_unit — mirror of per_unit_any(). The wire encodes `per_unit` as a
   BOOL (engine/src/ability/effect_decoder_gen.rs:89), and the C decoder only
   copies I64-tagged values into the struct field, so the decoded truth lives in
   the extras table. Both are consulted. */
static int cr_per_unit(const AbilityEffect *e) {
    if (!e) return 0;
    if (e->per_unit) return 1;
    return rbe_per_unit_int(e) == 1;
}

static int cr_per_unit_reduction(const AbilityEffect *e, const GameState *g,
                                 int actor, int hand_count) {
    /* Rust util.rs:156-158: per_unit_location_any().or(location_any())
       — NOT per_unit_type, which names the grouping unit (枚 / group_name /
       unit) and is never a zone. */
    const char *pul  = rbe_per_unit_location_str(e);
    const char *loc  = rbe_location_str(e);
    const char *zone = pul ? pul : (loc ? loc : "hand");
    int raw_count;
    char gbuf[128];
    /* util.rs:236-243 per_unit_cost_reduction — the BRANCH test is a presence
       test on the whole list (`group_names_any().is_some()`), but the stage
       scan that follows is filtered by `effect.group_name()` = `.first()`. The
       C passed the joined CSV to the single-token matcher. */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE) && rbe_group_names_str(e)) {
        const char *gn = rbe_group_names_str(e);
        const RbPlayer *P = &g->p[actor];
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = P->stage[s];
            if (id != RB_EMPTY_SLOT && rb_card_matches_group_str(id,
                    rb_cost_group_name_first(gn, gbuf, sizeof gbuf))) n++;
        }
        raw_count = n;
    } else {
        raw_count = hand_count;
    }
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count : 1;
    int exclude_self = rbe_exclude_self_int(e) == 1;
    int effective = exclude_self ? (raw_count > 0 ? raw_count - 1 : 0) : raw_count;
    int value = rbe_value_atoi(e, 1);
    return (effective / per_unit_count) * value;
}

/* cond_get_state — mirror of Condition::get_state(): the literal string of the
   `state` field, or NULL when the condition carries none. */
static const char *cond_get_state(const Condition *c) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, "state"))
            return c->fields[i].v.tag == RB_TAG_STR ? c->fields[i].v.s : NULL;
    return NULL;
}

static int cr_scan_one_effect(int src_card_id, const AbilityEffect *eff, int target_id,
                              const Card *target_card, const GameState *g,
                              int actor, int hand_count, int hand_guard) {
    if (!eff || rb_effect_action_type(eff) != RB_ACTION_MODIFY_COST) return -1;
    const char *op  = rbe_operation_str(eff);
    const char *loc = rbe_location_str(eff);
    if (!(op && !strcmp(op, "subtract"))) return -1;
    if (!(loc && rb_core_zone_is(loc, RB_CORE_ZONE_HAND))) return -1;
    /* util/cost.rs:117-128 self_effect_zone_ok -- a self-targeting effect acts
       only in the zone it names: `self_target_any() == Some(true)` then
       `source_any() == owner_zone`. §2 scans STAGE cards and §3 the SUCCESS
       zone (hand_guard tells them apart), so a 「手札にあるこのメンバーカード」
       self-reduction on either must not discount another card being played.
       Without this, a staged 渡辺 曜 triple discounted an unrelated hand card
       by its whole hand size (parity_cost_discount
       h_on_stage_card_ignores_hand_for_other_card_cost, got 3 expected 0). */
    {
        int self_t = (eff->self_target_field[0] &&
                      !strcmp(eff->self_target_field, "true"));
        if (!eff->self_target_field[0] && rbe_self_target_int(eff) == 1) self_t = 1;
        if (self_t) {
            const char *src = rb_effect_source_str(eff);
            const char *owner_zone = hand_guard ? "stage" : "success_live_card_zone";
            if (src && strcmp(src, owner_zone)) return -1;
        }
    }
    if (hand_guard && eff->condition) {
        for (uint32_t i = 0; i < eff->condition->n_fields; i++) {
            if (eff->condition->fields[i].key &&
                !strcmp(eff->condition->fields[i].key, "location") &&
                eff->condition->fields[i].v.tag == RB_TAG_STR &&
                eff->condition->fields[i].v.s &&
                !strcmp(eff->condition->fields[i].v.s, "hand"))
                return -1;
        }
    }
    /* util.rs:359-375 — a wait-gated aura only applies while at least one of
       the player's own stage members matching group_names is in the wait
       state. Dropping this branch made wait-gated cost auras permanent. */
    {
        const char *st = cond_get_state(eff->condition);
        if (st && rb_effect_state_is(st, RB_ES_WAIT)) {
            const char *groups = rbe_group_names_str(eff);
            const RbPlayer *St = &g->p[actor];
            int met = 0;
            for (int s = 0; s < RB_STAGE_SIZE; s++) {
                int id = St->stage[s];
                if (id == RB_EMPTY_SLOT) continue;
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, id);
                if (!ori || !rb_effect_state_is(ori, RB_ES_WAIT)) continue;
                if (groups && *groups) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_2D(char, buf, 16, 64);
                    if (!buf) continue;
#else
                    char buf[16][64];
#endif
                    int n = rb_cost_split_csv(groups, buf, 16);
                    int any = 0;
                    for (int k = 0; k < n; k++)
                        if (rb_card_matches_group_str(id, buf[k])) { any = 1; break; }
                    if (!any) continue;
                }
                met = 1;
                break;
            }
            if (!met) return -1;
        }
    }
    /* util/cost.rs:438-443 -- the FULL condition, not only the wait-state arm
       above (which stays as the already-measured subset). */
    if (!cr_condition_allows(g, actor, src_card_id, eff)) return -1;
    /* util.rs:477-480 scan_abilities_for_cost_reduction — this twin spells out
       `rb_cost_card_matches_any_group(card_db, target_id, gns)` (util.rs:799), NOT
       `group_name()`. A split-and-accept-any compare, so 「『A』と『B』の」 auras
       reach a card in either group. The joined CSV matched neither. */
    const char *gn = rbe_group_names_str(eff);
    if (gn && !rb_cost_card_matches_any_group(target_id, gn)) return -1;
    if (rbe_cost_limit_has(eff) && target_card->cost != rbe_cost_limit_int(eff)) return -1;
    if (!rb_cost_threshold_met(target_card, eff)) return -1;
    const char *ct = rb_cost_card_type_any(eff);
    if (ct && !rb_effect_card_type_is(ct, RB_ECT_MEMBER_CARD)) return -1;
    const char *af = rbe_ability_filter_str(eff);
    if (af && !strcmp(af, "no_ability") &&
        rb_card_num_abilities((uint32_t)target_id) > 0)
        return -1;
    if (cr_per_unit(eff)) return cr_per_unit_reduction(eff, g, actor, hand_count);
    return rbe_value_atoi(eff, 1);
}

static int cr_scan_one_effect_source(int src_card_id, int target_id,
                                     const Card *target_card, const GameState *g,
                                     int actor, int hand_count, int hand_guard);

static int cr_calc_reduction(const GameState *g, int actor, int card_id,
                             const Card *card) {
    int cost_reduction = 0;
    /* util/cost.rs:142 -- `hand_count = player.hand.cards.len()`; the card being
       played is STILL IN HAND at this point (compute_play_cost is called before
       the hand removal, phases.rs:1970). The old `hand.n + 1` reconstructed the
       count for a POST-removal caller that no longer exists, so a per-unit
      「このカード以外の手札1枚につき」 counted one card too many:
       parity_cost_discount i_hand_size_reduces_play_cost_with_zero_floor priced
       20 - 3 = 17 where Rust prices 20 - 2 = 18. */
    int hand_count = g->p[actor].hand.n;
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int ai = 0; ai < n; ai++) {
        const Ability *ab = rb_card_ability_get((uint32_t)card_id, ai);
        if (!ab) continue;
        if (ab->effect) {
            const AbilityEffect *mc = cr_find_modify_cost(ab->effect, "subtract", "hand");
            if (mc && cr_reduction_matches(g, actor, mc, card_id, card)) {
                /* util/cost.rs:194-196 -- `ctx.allows(mod_cost)` evaluates the
                   whole condition, not just the field filters. */
                int cond_ok = 1;
                if (mc->condition)
                    cond_ok = rb_eval_condition_for_host(g, actor, card_id,
                                                         mc->condition);
                if (!cond_ok) continue;
                if (cr_per_unit(mc))
                    cost_reduction = cr_per_unit_reduction(mc, g, actor, hand_count);
                else {
                    int v = rbe_value_atoi(mc, 1);
                    if (v > cost_reduction) cost_reduction = v;
                }
            }
        }
    }
    {
        const RbPlayer *P = &g->p[actor];
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = P->stage[s];
            if (id == RB_EMPTY_SLOT) continue;
            int r = cr_scan_one_effect_source(id, card_id, card, g, actor,
                                             hand_count, 1);
            if (r >= 0) cost_reduction += r;
        }
    }
    /* util/cost.rs:237-243 -- §3 is scanned ALWAYS ("Always scanned (the old
       `if cost_reduction == 0` gate silently masked a qualifying success-zone
       reduction whenever §1/§2 had found one)"); within the success zone the
       FIRST qualifying effect wins ("この効果は重複しない"). The C kept the
       removed gate. */
    {
        const RbPlayer *P = &g->p[actor];
        for (int i = 0; i < P->success.n; i++) {
            int id = P->success.cards[i];
            int r = cr_scan_one_effect_source(id, card_id, card, g, actor,
                                             hand_count, 0);
            if (r >= 0) { cost_reduction += r; break; }
        }
    }
    return cost_reduction;
}

static int cr_scan_one_effect_source(int src_card_id, int target_id,
                                     const Card *target_card, const GameState *g,
                                     int actor, int hand_count, int hand_guard) {
    int n = rb_card_num_abilities((uint32_t)src_card_id);
    for (int ai = 0; ai < n; ai++) {
        const Ability *ab = rb_card_ability_get((uint32_t)src_card_id, ai);
        if (!ab) continue;
        int r = -1;
        if (ab->effect)
            r = cr_scan_one_effect(src_card_id, ab->effect, target_id, target_card, g,
                                   actor, hand_count, hand_guard);
        if (r >= 0) return r;
    }
    return -1;
}

int rb_compute_play_cost(const GameState *g, int actor, int card_id,
                         int set_override) {
    /* util/cost.rs:334-368 compute_play_cost -- the single source of truth for
       a played card's price:
         effective_base = set-override (when present and != base) or base;
         cost           = effective_base - calculate_play_cost_reduction;
         cost          += constant cost modifier (POSITIVE part only);
       The old body added a hand-rolled success-zone +1 scan -- a duplicate of
       the constant pass, applied even to an IN-HAND card -- and never read the
       constant modifier at all. Q155 is explicit
       (success_zone_stage_cost_deploy_energy_test.rs:36-52): the stage-only +1
       never touches the deploy cost, and an in-hand copy carries no modifier;
       it applies to the STAGED member's cost, where the constant pass records
       it in mods (read by the baton credit, phases.rs:1955-1964). */
    /* Q305 (util/cost.rs:343): a set-override is the cost later reductions
       price against, so it is applied BEFORE the reduction. */
    Card card;
    if (!rb_decode_card_by_index((uint32_t)card_id, &card)) return 0;
    int base_cost = card.cost;
    int mods_set = rb_mods_get_cost_set((RbMods *)&g->mods, card_id);
    int ov = set_override != 0 ? set_override : mods_set;
    int effective_base = (ov != 0 && ov != base_cost) ? ov : base_cost;
    int reduction = cr_calc_reduction(g, actor, card_id, &card);
    int cost = effective_base - reduction;
    if (cost < 0) cost = 0;
    int constant_add = rb_mods_get_cost((RbMods *)&g->mods, card_id) - mods_set;
    if (constant_add > 0) cost += constant_add;
    if (cost > 255) cost = 255;
    rb_free_card(&card);
    return cost;
}

/* ── Typed per-unit modify_cost descriptor (R7) ──────────────────────────
   Both the inline activation path (resolver.c) and the processed-entry path
   (game_state_ability_process.c) used to re-derive the same `per_unit_type`
   string dispatch and `(units / per_unit_count) * unit` arithmetic. One typed
   plan replaces the duplicate stringly logic; callers only differ in how they
   own the rewritten energy_count string on the cloned cost. */

int rb_pu_cost_plan(const GameState *g, const AbilityEffect *cost,
                    const AbilityEffect *mod_cost, int groups_player,
                    RbPuCostPlan *out) {
    if (!g || !cost || !mod_cost || !out) return 0;
    memset(out, 0, sizeof(*out));
    int per_unit_count = 1;
    if (mod_cost->per_unit_count > 0) per_unit_count = mod_cost->per_unit_count;
    else if (rbe_per_unit_count_has(mod_cost))
        per_unit_count = atoi(rbe_per_unit_count_str(mod_cost));
    if (per_unit_count < 1) per_unit_count = 1;
    int unit = mod_cost->count >= 0 ? mod_cost->count : 1;
    const char *put = rbe_per_unit_type_str(mod_cost);
    if (!put) return 0;

    int units = 0;
    if (!strcmp(put, "group_name")) {
        /* Only energy costs fold the stage-group discount. */
        if (rb_effect_action_type(cost) != RB_ACTION_PAY_ENERGY) return 0;
        out->kind = RB_PU_COST_GROUP_NAME;
        units = rb_distinct_stage_groups(g, groups_player);
    } else if (!strcmp(put, "success_live_card_zone") ||
               !strcmp(put, "success_live_zone") ||
               !strcmp(put, "live_card_zone") ||
               !strcmp(put, "live_zone")) {
        /* Rust gates the success-zone discount on a move_cards cost and
           resolves the zone's owner from the queue ENTRY, defaulting to p1. */
        if (rb_effect_action_type(cost) != RB_ACTION_MOVE_CARDS) return 0;
        out->kind = RB_PU_COST_SUCCESS_LIVE;
        int pl = 0;
        int cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[cur].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                pl = pid[1] - '1';
        }
        out->player = pl;
        units = g->p[pl].success.n;
    } else {
        return 0;
    }
    out->per_unit_count = per_unit_count;
    out->unit = unit;
    out->units = units;
    out->reduction = (units / per_unit_count) * unit;
    return 1;
}

