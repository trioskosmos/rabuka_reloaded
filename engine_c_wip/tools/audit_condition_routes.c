/* Condition-route census (R8): decode all abilities, walk every Condition
 * node, and for the four shape-routed families (Location, Comparison,
 * Resource, State) print the parser-stamped `condition_route` beside the
 * routing-relevant field-presence shape the legacy C ladder keyed on.
 * Verifies that every stamped route maps onto exactly one ladder arm before
 * the family wrappers are re-routed to fail-closed typed dispatch (Rust
 * ability/condition/routes.rs mirror). Compile with:
 *   cc -std=c11 -O2 -Iinclude -Isrc -Isrc/core/generated \
 *      -o /tmp/rb_route_audit tools/audit_condition_routes.c $(OBJ_LIB)
 */
#define RB_CONDITION_TYPES_TABLE
#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *ROUTES[] = {
    "selected_stat_superlative", "blade_superlative", "both",
    "highest_cost_on_stage", "all_cost", "generic",
    "plain", "card_count", "multi_location",
    "resource", "card_blade",
    "state_change", "energy_state", "stage_state",
};

typedef struct {
    int variant, route, n;
    /* routing-relevant presence flags, in print order */
    int count, op, values, position, poscmp, ctgt, distinct, all, agg_total,
        same_unit, paid_cost, orig_val, check_self, baton, att, prop,
        heart_type, any_loc, refcard, fromto, estate, rtype, act_cost;
    char ctype[16], loc[28];
} Row;
static Row rows[256];
static int n_rows, n_cond, unknown_route, missing_route;

static int route_code(const char *s) {
    if (!s) return -1;
    for (unsigned i = 0; i < sizeof ROUTES / sizeof ROUTES[0]; i++)
        if (!strcmp(s, ROUTES[i])) return (int)i;
    return -2;
}

static const CondValue *cf(const Condition *c, const char *key) {
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, key))
            return &c->fields[i].v;
    return NULL;
}
static int has(const Condition *c, const char *k) { return cf(c, k) != NULL; }
static int truthy(const Condition *c, const char *k) {
    const CondValue *v = cf(c, k);
    if (!v) return 0;
    if (v->tag == RB_TAG_TRUE) return 1;
    if (v->tag == RB_TAG_STR && v->s) return strcmp(v->s, "true") == 0 ||
                                              strcmp(v->s, "false") != 0;
    return 0;
}

static void census(const Condition *c) {
    if (!c) return;
    if (c->variant != RB_COND_LOCATION && c->variant != RB_COND_COMPARISON &&
        c->variant != RB_COND_RESOURCE && c->variant != RB_COND_STATE) return;
    if (n_rows >= 256) return;
    n_cond++;
    rb_cond_project_typed((Condition *)c);
    const char *rt = c->typed.f_condition_route;
    int rc = route_code(rt);
    if (rc == -2) { unknown_route++; printf("UNKNOWN ROUTE spelling '%s'\n", rt); return; }
    if (rc < 0) missing_route++;

    Row probe; memset(&probe, 0, sizeof probe);
    probe.variant = c->variant; probe.route = rc;
    probe.count = has(c, "count");
    probe.op = has(c, "operator");
    { const CondValue *v = cf(c, "values"); probe.values = v && v->tag == RB_TAG_ARRAY && v->arr_n > 0; }
    probe.position = has(c, "position");
    probe.poscmp = has(c, "position_compare");
    probe.ctgt = has(c, "comparison_target");
    probe.distinct = has(c, "distinct");
    probe.all = truthy(c, "all");
    { const char *a = rb_cond_str(c, RB_CF_AGGREGATE); probe.agg_total = a && !strcmp(a, "total"); }
    probe.same_unit = truthy(c, "same_unit_name");
    probe.paid_cost = truthy(c, "paid_cost_this_turn");
    probe.orig_val = truthy(c, "original_value");
    probe.check_self = truthy(c, "check_self");
    probe.baton = has(c, "baton_touch_trigger");
    probe.att = truthy(c, "activated_this_turn");
    probe.prop = has(c, "card_property");
    probe.heart_type = has(c, "heart_type");
    probe.any_loc = truthy(c, "any_location");
    probe.refcard = has(c, "reference_card");
    probe.fromto = has(c, "from_state") || has(c, "to_state") || has(c, "trigger_event");
    probe.estate = has(c, "energy_state");
    probe.rtype = has(c, "resource_type");
    { const char *ct = rb_cond_str(c, RB_CF_COMPARISON_TYPE);
      probe.act_cost = ct && !strcmp(ct, "cost") && has(c, "location") &&
                       rb_cond_str(c, RB_CF_LOCATION) &&
                       !strcmp(rb_cond_str(c, RB_CF_LOCATION), "activating_card");
      snprintf(probe.ctype, sizeof probe.ctype, "%s", ct ? ct : "-"); }
    { const char *loc = rb_cond_str(c, RB_CF_LOCATION);
      if (!loc) { const CondValue *ls = cf(c, "locations");
                  if (ls && ls->tag == RB_TAG_ARRAY && ls->arr_n > 0 &&
                      ls->arr[0].tag == RB_TAG_STR) loc = ls->arr[0].s; }
      snprintf(probe.loc, sizeof probe.loc, "%.24s", loc ? loc : "-"); }

    for (int r = 0; r < n_rows; r++) {
        Row *x = &rows[r];
        if (x->variant == probe.variant && x->route == probe.route &&
            x->count == probe.count && x->op == probe.op &&
            x->values == probe.values && x->position == probe.position &&
            x->poscmp == probe.poscmp && x->ctgt == probe.ctgt &&
            x->distinct == probe.distinct && x->all == probe.all &&
            x->agg_total == probe.agg_total && x->same_unit == probe.same_unit &&
            x->paid_cost == probe.paid_cost && x->orig_val == probe.orig_val &&
            x->check_self == probe.check_self && x->baton == probe.baton &&
            x->att == probe.att && x->prop == probe.prop &&
            x->heart_type == probe.heart_type && x->any_loc == probe.any_loc &&
            x->refcard == probe.refcard && x->fromto == probe.fromto &&
            x->estate == probe.estate && x->rtype == probe.rtype &&
            x->act_cost == probe.act_cost &&
            !strcmp(x->ctype, probe.ctype) && !strcmp(x->loc, probe.loc)) {
            x->n++; return;
        }
    }
    rows[n_rows++] = probe;
}

static void walk_cond(const Condition *c, int depth) {
    if (!c || depth > 64) return;
    census(c);
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondValue *v = &c->fields[i].v;
        if (v->tag == RB_TAG_OBJECT || v->tag == RB_TAG_OBJVAR)
            walk_cond(v->cond, depth + 1);
        else if (v->tag == RB_TAG_ARRAY && v->arr)
            for (uint16_t j = 0; j < v->arr_n; j++)
                if (v->arr[j].tag == RB_TAG_OBJECT || v->arr[j].tag == RB_TAG_OBJVAR)
                    walk_cond(v->arr[j].cond, depth + 1);
    }
}

static void walk_effect(const AbilityEffect *e, int depth) {
    if (!e || depth > 64) return;
    walk_cond(e->condition, depth + 1);
    walk_cond(e->alternative_condition, depth + 1);
    walk_cond(e->activation_condition, depth + 1);
    walk_cond(e->result_condition, depth + 1);
    for (int i = 0; i < e->n_child; i++) walk_effect(e->child[i], depth + 1);
    for (int i = 0; i < e->n_options; i++) walk_effect(e->options[i], depth + 1);
    walk_effect(e->primary_effect, depth + 1);
    walk_effect(e->alternative_effect, depth + 1);
    walk_effect(e->look_action, depth + 1);
    walk_effect(e->select_action, depth + 1);
    walk_effect(e->followup_action, depth + 1);
    walk_effect(e->optional_action, depth + 1);
    walk_effect(e->conditional_action, depth + 1);
    walk_effect(e->gained_effect, depth + 1);
    walk_effect(e->resource_on_select, depth + 1);
    walk_effect(e->opponent_action, depth + 1);
}

static const char *variant_name(int v) {
    switch (v) {
    case RB_COND_LOCATION: return "Location";
    case RB_COND_COMPARISON: return "Comparison";
    case RB_COND_RESOURCE: return "Resource";
    case RB_COND_STATE: return "State";
    default: return "?";
    }
}

int main(void) {
    if (rb_load("src") != 0) { printf("FATAL load\n"); return 2; }
    for (uint32_t i = 0; i < rb_num_abilities(); i++) {
        Ability a;
        if (!rb_decode_ability(i, &a)) continue;
        walk_effect(a.effect, 0);
        walk_effect(a.cost, 0);
        rb_free_ability(&a);
    }
    printf("routed-family conditions: %d; unknown route spellings: %d; missing routes: %d\n\n",
           n_cond, unknown_route, missing_route);
    for (int r = 0; r < n_rows; r++) {
        Row *x = &rows[r];
        printf("%-10s route=%-26s n=%-4d ctype=%-14s loc=%-24s "
               "cnt%d op%d val%d pos%d poscmp%d ctgt%d dist%d all%d aggTotal%d "
               "sameUnit%d paidCost%d origVal%d self%d baton%d att%d prop%d "
               "htype%d anyLoc%d refcard%d fromto%d estate%d rtype%d actCost%d\n",
               variant_name(x->variant),
               x->route >= 0 ? ROUTES[x->route] : "<MISSING>", x->n,
               x->ctype, x->loc,
               x->count, x->op, x->values, x->position, x->poscmp, x->ctgt,
               x->distinct, x->all, x->agg_total, x->same_unit, x->paid_cost,
               x->orig_val, x->check_self, x->baton, x->att, x->prop,
               x->heart_type, x->any_loc, x->refcard, x->fromto, x->estate,
               x->rtype, x->act_cost);
    }
    return 0;
}
