/* R1h typed-invariant audit: verify the decoded corpus's action/zone ordinals
 * round-trip cleanly through their canonical string views. Compile with:
 *   cc -std=c11 -O2 -Iinclude -Isrc -Isrc/core/generated -DRB_NO_FLAT_ISA \
 *      -o /tmp/r1h_audit tools/r1h_action_zone_audit.c $(OBJ_LIB)
 * Pre-migration (R1g) this measured 2,665 effects, 0 unknown actions and 0
 * zone aliases, proving `char *action/source/destination` could be deleted. */
#include "rabuka_internal.h"
#include <stdio.h>

static int n_eff, n_act, n_src, n_dst, n_bad;

static void walk(const AbilityEffect *e, int depth) {
    if (!e || depth > 64) return;
    n_eff++;
    if (e->action_type_valid) {
        n_act++;
        if (e->action_type < 0 || !rb_effect_action_str(e)) { n_bad++; printf("  BAD action_type=%d\n", e->action_type); }
    }
    if (e->source_zone_valid) {
        n_src++;
        if (!rb_effect_source_str(e)) { n_bad++; printf("  BAD source_zone_id=%d\n", e->source_zone_id); }
    }
    if (e->dest_zone_valid) {
        n_dst++;
        if (!rb_effect_dest_str(e)) { n_bad++; printf("  BAD dest_zone_id=%d\n", e->dest_zone_id); }
    }
    for (int i = 0; i < e->n_child; i++) walk(e->child[i], depth + 1);
    for (int i = 0; i < e->n_options; i++) walk(e->options[i], depth + 1);
    walk(e->primary_effect, depth + 1);
    walk(e->alternative_effect, depth + 1);
    walk(e->look_action, depth + 1);
    walk(e->select_action, depth + 1);
    walk(e->followup_action, depth + 1);
    walk(e->optional_action, depth + 1);
    walk(e->conditional_action, depth + 1);
    walk(e->gained_effect, depth + 1);
    walk(e->resource_on_select, depth + 1);
    walk(e->opponent_action, depth + 1);
}

int main(void) {
    if (rb_load("src") != 0) { printf("FATAL load\n"); return 2; }
    for (uint32_t i = 0; i < rb_num_abilities(); i++) {
        Ability a;
        if (!rb_decode_ability(i, &a)) continue;
        walk(a.effect, 0);
        walk(a.cost, 0);
        rb_free_ability(&a);
    }
    printf("effects=%d typed_action=%d typed_source=%d typed_dest=%d bad=%d\n",
           n_eff, n_act, n_src, n_dst, n_bad);
    return n_bad != 0;
}
