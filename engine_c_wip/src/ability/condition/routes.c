/* Typed condition-route dispatch — mirror of engine/src/ability/condition/routes.rs.
 *
 * Every parser-stamped Location/Comparison/Resource/State condition carries a
 * `condition_route` wire field (cards/ability_extraction/parser_routes.py),
 * projected once into `Condition.typed.f_cond_route` by rb_cond_project_typed.
 * This file is the ONE place that maps that typed discriminant onto an
 * evaluator; it never inspects sibling field presence to choose an evaluator.
 * A missing route or a route belonging to another family fails closed with an
 * error diagnostic, exactly like Rust's `ability/condition/routes.rs`. */
#include "../condition_internal.h"
#include <stdio.h>

static int cond_route_fail_closed(const char *family, const Condition *c) {
    if (rb_debug_enabled("RB_COND_DEBUG") || rb_debug_enabled("RB_ROUTE_DEBUG"))
        fprintf(stderr, "[ROUTE] %s condition has non-%s/missing route %s — failing closed\n",
                family, family,
                (c && c->typed.f_condition_route) ? c->typed.f_condition_route : "(null)");
    return 0;
}

int rb_cond_route_location(const RbCondCtx *ctx, const Condition *c) {
    switch ((RbCondRoute)c->typed.f_cond_route) {
    case RB_COND_ROUTE_LOCATION_PLAIN:
    case RB_COND_ROUTE_LOCATION_CARD_COUNT:
        return eval_location(ctx, c);
    case RB_COND_ROUTE_LOCATION_MULTI_LOCATION:
        return eval_multi_location(ctx, c);
    default:
        return cond_route_fail_closed("location", c);
    }
}

int rb_cond_route_comparison(const RbCondCtx *ctx, const Condition *c) {
    switch ((RbCondRoute)c->typed.f_cond_route) {
    case RB_COND_ROUTE_COMPARISON_SELECTED_STAT_SUPERLATIVE:
    case RB_COND_ROUTE_COMPARISON_BLADE_SUPERLATIVE:
    case RB_COND_ROUTE_COMPARISON_GENERIC:
        return eval_comparison_inner(ctx, c);
    case RB_COND_ROUTE_COMPARISON_BOTH:
        return eval_both_condition(ctx, c);
    case RB_COND_ROUTE_COMPARISON_HIGHEST_COST_ON_STAGE:
        return eval_highest_cost(ctx, c);
    case RB_COND_ROUTE_COMPARISON_ALL_COST:
        return eval_all_cost_comparison(ctx, c);
    default:
        return cond_route_fail_closed("comparison", c);
    }
}

int rb_cond_route_resource(const RbCondCtx *ctx, const Condition *c) {
    switch ((RbCondRoute)c->typed.f_cond_route) {
    case RB_COND_ROUTE_RESOURCE_RESOURCE:
    case RB_COND_ROUTE_RESOURCE_CARD_BLADE:
        return eval_resource_count(ctx, c);
    default:
        return cond_route_fail_closed("resource", c);
    }
}

int rb_cond_route_state(const RbCondCtx *ctx, const Condition *c) {
    switch ((RbCondRoute)c->typed.f_cond_route) {
    case RB_COND_ROUTE_STATE_STATE_CHANGE:
    case RB_COND_ROUTE_STATE_ENERGY_STATE:
    case RB_COND_ROUTE_STATE_STAGE_STATE:
        return eval_state(ctx, c);
    default:
        return cond_route_fail_closed("state", c);
    }
}
