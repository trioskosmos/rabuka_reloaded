/* vm_condition_decode.c — ConditionLocals + generated-style condition decoder
   Split from vm.c (R3). Behaviour-preserving extraction. */

#include "vm_internal.h"
#include "rabuka_internal.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <stddef.h>

/* ── Condition decoder helpers (ported from condition_decoder_gen.rs) ── */

/* ConditionLocals accumulator — mirrors Rust ConditionLocals struct.
   All string fields are NULL when absent. Arrays are NULL with n=0 when absent.
   Scalar fields use a separate 'has_' flag. */
typedef struct {
    char *ability_filter;
    char **ability_filter_triggers; int n_ability_filter_triggers;
    char *action_reference;
    char *activation_position;
    char *aggregate;
    int all; int has_all;
    int all_areas; int has_all_areas;
    int all_members; int has_all_members;
    char **any_of; int n_any_of;
    int appearance; int has_appearance;
    char *appearance_source;
    char *area_direction;
    char *baton_touch_source;
    int baton_touch_trigger; int has_baton_touch_trigger;
    int blade_greater_than_all; int has_blade_greater_than_all;
    int blade_limit; int has_blade_limit;
    int blade_limit_operator; int has_blade_limit_operator;
    int cache; int has_cache;
    char **card_names; int n_card_names;
    char *card_property;
    char *card_type;
    Condition *cause;
    char **characters; int n_characters;
    int check_self; int has_check_self;
    char *comparison_source;
    char *comparison_target;
    char *comparison_type;
    Condition *condition;
    Condition **conditions; int n_conditions;
    int cost_limit; int has_cost_limit;
    int cost_limit_operator; int has_cost_limit_operator;
    char *cost_reference_character;
    int cost_reference_operator; int has_cost_reference_operator;
    int cost_total; int has_cost_total;
    int cost_total_operator; int has_cost_total_operator;
    int count; int has_count;
    int delta; int has_delta;
    char *destination;
    char *distinct;
    AbilityEffect *effect;
    int energy_placed; int has_energy_placed;
    char *energy_state;
    char **exclude_characters; int n_exclude_characters;
    char **exclude_group_names; int n_exclude_group_names;
    int exclude_self; int has_exclude_self;
    char *from_state;
    char **group_names; int n_group_names;
    char *group_reference;
    char **heart_colors; int n_heart_colors;
    char *heart_source;
    char *heart_type;
    char *location;
    char **locations; int n_locations;
    int min_baton_touch_count; int has_min_baton_touch_count;
    char *movement;
    /* T7 — the five keys Rust's ConditionCommon carries and this decoder did
     * not, so each of them used to reach the catch-all and be DROPPED.
     * Corpus counts over the 985 shipped abilities (make t7-wire):
     *   any_location        18 nodes / 18 abilities
     *   activated_this_turn  3 /  1
     *   paid_cost_this_turn  1 /  1
     *   text              680 / 504
     *   trigger_event     131 / 112
     * Rust: condition_decoder_gen.rs:137 / :25 / :84 / :234 / :25,:168 and
     * core/card.rs:3198 / :3242 / :3248 / :3218 / :3223. */
    int any_location; int has_any_location;
    int activated_this_turn; int has_activated_this_turn;
    int paid_cost_this_turn; int has_paid_cost_this_turn;
    char *text;
    Condition *trigger_event;
    int negation; int has_negation;
    int no_excess_heart; int has_no_excess_heart;
    char *cond_operator;
    AbilityEffect **options; int n_options;
    int original_value; int has_original_value;
    char *phase;
    char *phase_target;
    char *position;
    char *position_compare;
    char **positions_characters; int n_positions_characters;
    char *reference_card;
    int require_position_cards; int has_require_position_cards;
    char *resource_type;
    int same_name; int has_same_name;
    char *scope;
    int self_effect_only; int has_self_effect_only;
    int self_target; int has_self_target;
    int shuffle; int has_shuffle;
    char *source;
    char *state;
    char *sub_checks;
    char *target;
    char *temporal;
    char *temporal_scope;
    char *to_state;
    int turn_number; int has_turn_number;
    char *unit;
    uint8_t *values; int n_values;
    int yell_trigger; int has_yell_trigger;
} ConditionLocals;

/* Helper: add a string field to Condition */
static void cond_add_str(Condition *c, const char *key, const char *val) {
    if (!c || !key || !val) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_STR;
    f->v.s = rb_vm_strdup(val);
    c->n_fields++;
}

/* Operator Option<Operator> -> canonical as_str() string field (or omitted when
   None/unrecognized), matching vm.rs read_operator_value and condition.c's
   get_str readers. Previously stored via cond_add_i64, so get_str returned NULL
   and every comparison silently fell back to >= (or =). */
static void cond_add_op(Condition *c, const char *key, int op) {
    const char *s = rb_operator_to_str(op);
    if (s) cond_add_str(c, key, s);
}

/* Helper: add an i64 field to Condition */
static void cond_add_i64(Condition *c, const char *key, int64_t val) {
    if (!c || !key) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_I64;
    f->v.i = val;
    c->n_fields++;
}

/* Helper: add a bool field to Condition */
static void cond_add_bool(Condition *c, const char *key, int val) {
    if (!c || !key) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = val ? RB_TAG_TRUE : RB_TAG_FALSE;
    f->v.b = val;
    c->n_fields++;
}

/* Helper: add a nested condition field */
static void cond_add_cond(Condition *c, const char *key, Condition *val) {
    if (!c || !key || !val) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_OBJVAR;
    f->v.cond = val;
    c->n_fields++;
}

/* Helper: add a string array field */
static void cond_add_str_array(Condition *c, const char *key, char **arr, int n) {
    if (!c || !key || !arr || n <= 0) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_ARRAY;
    f->v.arr_n = n;
    f->v.arr = malloc(sizeof(CondValue) * n);
    if (f->v.arr) {
        for (int i = 0; i < n; i++) {
            f->v.arr[i].tag = RB_TAG_STR;
            f->v.arr[i].s = rb_vm_strdup(arr[i] ? arr[i] : "");
        }
    }
    c->n_fields++;
}

/* Helper: add a u8 array field */
static void cond_add_u8_array(Condition *c, const char *key, uint8_t *arr, int n) {
    if (!c || !key || !arr || n <= 0) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_ARRAY;
    f->v.arr_n = n;
    f->v.arr = malloc(sizeof(CondValue) * n);
    if (f->v.arr) {
        for (int i = 0; i < n; i++) {
            f->v.arr[i].tag = RB_TAG_I64;
            f->v.arr[i].i = arr[i];
        }
    }
    c->n_fields++;
}

/* Helper: add an effect array field */
static void cond_add_effect_array(Condition *c, const char *key, AbilityEffect **arr, int n) {
    if (!c || !key || !arr || n <= 0) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_ARRAY;
    f->v.arr_n = n;
    f->v.arr = malloc(sizeof(CondValue) * n);
    if (f->v.arr) {
        for (int i = 0; i < n; i++) {
            f->v.arr[i].tag = RB_TAG_OBJVAR;
            f->v.arr[i].cond = (Condition *)arr[i]; /* AbilityEffect* cast to Condition* for storage */
        }
    }
    c->n_fields++;
}

/* Helper: add a condition array field */
static void cond_add_cond_array(Condition *c, const char *key, Condition **arr, int n) {
    if (!c || !key || !arr || n <= 0) return;
    if (c->n_fields >= RB_MAX_COND_FIELD) return;
    CondField *f = &c->fields[c->n_fields];
    f->key = rb_vm_strdup(key);
    f->v.tag = RB_TAG_ARRAY;
    f->v.arr_n = n;
    f->v.arr = malloc(sizeof(CondValue) * n);
    if (f->v.arr) {
        for (int i = 0; i < n; i++) {
            f->v.arr[i].tag = RB_TAG_OBJVAR;
            f->v.arr[i].cond = arr[i];
        }
    }
    c->n_fields++;
}

/* Copy all common fields from locals to Condition */
static void cond_copy_common(Condition *c, const ConditionLocals *l) {
    if (l->ability_filter) cond_add_str(c, "ability_filter", l->ability_filter);
    if (l->ability_filter_triggers && l->n_ability_filter_triggers > 0)
        cond_add_str_array(c, "ability_filter_triggers", l->ability_filter_triggers, l->n_ability_filter_triggers);
    if (l->action_reference) cond_add_str(c, "action_reference", l->action_reference);
    if (l->activation_position) cond_add_str(c, "activation_position", l->activation_position);
    if (l->aggregate) cond_add_str(c, "aggregate", l->aggregate);
    if (l->has_all) cond_add_bool(c, "all", l->all);
    if (l->has_all_areas) cond_add_bool(c, "all_areas", l->all_areas);
    if (l->baton_touch_source) cond_add_str(c, "baton_touch_source", l->baton_touch_source);
    if (l->has_baton_touch_trigger) cond_add_bool(c, "baton_touch_trigger", l->baton_touch_trigger);
    if (l->has_blade_greater_than_all) cond_add_bool(c, "blade_greater_than_all", l->blade_greater_than_all);
    if (l->has_blade_limit) cond_add_i64(c, "blade_limit", l->blade_limit);
    if (l->has_blade_limit_operator) cond_add_op(c, "blade_limit_operator", l->blade_limit_operator);
    if (l->has_cache) cond_add_bool(c, "cache", l->cache);
    if (l->card_names && l->n_card_names > 0) cond_add_str_array(c, "card_names", l->card_names, l->n_card_names);
    if (l->card_property) cond_add_str(c, "card_property", l->card_property);
    if (l->card_type) cond_add_str(c, "card_type", l->card_type);
    if (l->characters && l->n_characters > 0) cond_add_str_array(c, "characters", l->characters, l->n_characters);
    if (l->has_check_self) cond_add_bool(c, "check_self", l->check_self);
    if (l->comparison_source) cond_add_str(c, "comparison_source", l->comparison_source);
    if (l->comparison_target) cond_add_str(c, "comparison_target", l->comparison_target);
    if (l->comparison_type) cond_add_str(c, "comparison_type", l->comparison_type);
    if (l->has_cost_limit) cond_add_i64(c, "cost_limit", l->cost_limit);
    if (l->has_cost_limit_operator) cond_add_op(c, "cost_limit_operator", l->cost_limit_operator);
    if (l->has_count) cond_add_i64(c, "count", l->count);
    if (l->has_delta) cond_add_bool(c, "delta", l->delta);
    if (l->destination) cond_add_str(c, "destination", l->destination);
    if (l->distinct) cond_add_str(c, "distinct", l->distinct);
    if (l->has_energy_placed) cond_add_bool(c, "energy_placed", l->energy_placed);
    if (l->energy_state) cond_add_str(c, "energy_state", l->energy_state);
    if (l->exclude_characters && l->n_exclude_characters > 0)
        cond_add_str_array(c, "exclude_characters", l->exclude_characters, l->n_exclude_characters);
    if (l->exclude_group_names && l->n_exclude_group_names > 0)
        cond_add_str_array(c, "exclude_group_names", l->exclude_group_names, l->n_exclude_group_names);
    if (l->has_exclude_self) cond_add_bool(c, "exclude_self", l->exclude_self);
    if (l->from_state) cond_add_str(c, "from_state", l->from_state);
    if (l->group_names && l->n_group_names > 0) cond_add_str_array(c, "group_names", l->group_names, l->n_group_names);
    if (l->group_reference) cond_add_str(c, "group_reference", l->group_reference);
    if (l->heart_colors && l->n_heart_colors > 0) cond_add_str_array(c, "heart_colors", l->heart_colors, l->n_heart_colors);
    if (l->heart_source) cond_add_str(c, "heart_source", l->heart_source);
    if (l->heart_type) cond_add_str(c, "heart_type", l->heart_type);
    if (l->location) cond_add_str(c, "location", l->location);
    if (l->locations && l->n_locations > 0) cond_add_str_array(c, "locations", l->locations, l->n_locations);
    if (l->has_min_baton_touch_count) cond_add_i64(c, "min_baton_touch_count", l->min_baton_touch_count);
    if (l->movement) cond_add_str(c, "movement", l->movement);
    /* T7 — keys Rust's ConditionCommon carries (card.rs:3198, :3242, :3248,
     * :3218, :3223). Copied here so every build_* variant carries them; each
     * was reaching the decode_condition_field catch-all and being dropped. */
    if (l->has_any_location) cond_add_bool(c, "any_location", l->any_location);
    if (l->has_activated_this_turn) cond_add_bool(c, "activated_this_turn", l->activated_this_turn);
    if (l->has_paid_cost_this_turn) cond_add_bool(c, "paid_cost_this_turn", l->paid_cost_this_turn);
    if (l->text) cond_add_str(c, "text", l->text);
    if (l->trigger_event) cond_add_cond(c, "trigger_event", l->trigger_event);
    if (l->has_negation) cond_add_bool(c, "negation", l->negation);
    if (l->has_no_excess_heart) cond_add_bool(c, "no_excess_heart", l->no_excess_heart);
    if (l->cond_operator) cond_add_str(c, "operator", l->cond_operator);
    if (l->has_original_value) cond_add_bool(c, "original_value", l->original_value);
    if (l->phase) cond_add_str(c, "phase", l->phase);
    if (l->phase_target) cond_add_str(c, "phase_target", l->phase_target);
    if (l->position) cond_add_str(c, "position", l->position);
    if (l->position_compare) cond_add_str(c, "position_compare", l->position_compare);
    if (l->positions_characters && l->n_positions_characters > 0)
        cond_add_str_array(c, "positions_characters", l->positions_characters, l->n_positions_characters);
    if (l->reference_card) cond_add_str(c, "reference_card", l->reference_card);
    if (l->has_require_position_cards) cond_add_bool(c, "require_position_cards", l->require_position_cards);
    if (l->resource_type) cond_add_str(c, "resource_type", l->resource_type);
    if (l->has_same_name) cond_add_bool(c, "same_name", l->same_name);
    if (l->scope) cond_add_str(c, "scope", l->scope);
    if (l->has_self_effect_only) cond_add_bool(c, "self_effect_only", l->self_effect_only);
    if (l->has_self_target) cond_add_bool(c, "self_target", l->self_target);
    if (l->has_shuffle) cond_add_bool(c, "shuffle", l->shuffle);
    if (l->source) cond_add_str(c, "source", l->source);
    if (l->state) cond_add_str(c, "state", l->state);
    if (l->sub_checks) cond_add_str(c, "sub_checks", l->sub_checks);
    if (l->target) cond_add_str(c, "target", l->target);
    if (l->temporal) cond_add_str(c, "temporal", l->temporal);
    if (l->temporal_scope) cond_add_str(c, "temporal_scope", l->temporal_scope);
    if (l->to_state) cond_add_str(c, "to_state", l->to_state);
    if (l->has_turn_number) cond_add_i64(c, "turn_number", l->turn_number);
    if (l->unit) cond_add_str(c, "unit", l->unit);
    if (l->values && l->n_values > 0) cond_add_u8_array(c, "values", l->values, l->n_values);
    if (l->has_yell_trigger) cond_add_bool(c, "yell_trigger", l->yell_trigger);
}

/* ── build_* functions (ported from condition_decoder_gen.rs) ── */

/* build_compound: variant 0 — compound / or_condition */
Condition *build_compound(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_COMPOUND;
    cond_copy_common(c, l);
    if (l->conditions && l->n_conditions > 0)
        cond_add_cond_array(c, "conditions", l->conditions, l->n_conditions);
    return c;
}

/* build_location: variant 1 — card_count_condition / location_condition */
Condition *build_location(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_LOCATION;
    cond_copy_common(c, l);
    if (l->unit) cond_add_str(c, "unit", l->unit);
    if (l->group_reference) cond_add_str(c, "group_reference", l->group_reference);
    if (l->heart_type) cond_add_str(c, "heart_type", l->heart_type);
    if (l->state) cond_add_str(c, "state", l->state);
    if (l->sub_checks) cond_add_str(c, "sub_checks", l->sub_checks);
    return c;
}

/* build_comparison: variant 2 — comparison / both / all_cost / highest_cost_on_stage */
Condition *build_comparison(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_COMPARISON;
    cond_copy_common(c, l);
    if (l->values && l->n_values > 0) cond_add_u8_array(c, "values", l->values, l->n_values);
    if (l->has_cost_total) cond_add_i64(c, "cost_total", l->cost_total);
    if (l->has_cost_total_operator) cond_add_op(c, "cost_total_operator", l->cost_total_operator);
    if (l->comparison_source) cond_add_str(c, "comparison_source", l->comparison_source);
    if (l->state) cond_add_str(c, "state", l->state);
    if (l->ability_filter) cond_add_str(c, "ability_filter", l->ability_filter);
    return c;
}

/* build_movement: variant 3 — movement_condition / has_moved / not_moved */
Condition *build_movement(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_MOVEMENT;
    cond_copy_common(c, l);
    if (l->movement) cond_add_str(c, "movement", l->movement);
    if (l->baton_touch_source) cond_add_str(c, "baton_touch_source", l->baton_touch_source);
    if (l->has_self_effect_only) cond_add_bool(c, "self_effect_only", l->self_effect_only);
    if (l->has_energy_placed) cond_add_bool(c, "energy_placed", l->energy_placed);
    if (l->area_direction) cond_add_str(c, "area_direction", l->area_direction);
    if (l->ability_filter) cond_add_str(c, "ability_filter", l->ability_filter);
    return c;
}

/* build_group: variant 4 — group_condition */
Condition *build_group(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_GROUP;
    cond_copy_common(c, l);
    if (l->has_all_members) cond_add_bool(c, "all_members", l->all_members);
    return c;
}

/* build_appearance: variant 5 — appearance_condition */
Condition *build_appearance(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_APPEARANCE;
    cond_copy_common(c, l);
    if (l->has_appearance) cond_add_bool(c, "appearance", l->appearance);
    if (l->positions_characters && l->n_positions_characters > 0)
        cond_add_str_array(c, "positions_characters", l->positions_characters, l->n_positions_characters);
    if (l->cost_reference_character) cond_add_str(c, "cost_reference_character", l->cost_reference_character);
    if (l->has_cost_reference_operator) cond_add_op(c, "cost_reference_operator", l->cost_reference_operator);
    if (l->appearance_source) cond_add_str(c, "appearance_source", l->appearance_source);
    return c;
}

/* build_temporal: variant 6 — temporal_condition */
Condition *build_temporal(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_TEMPORAL;
    cond_copy_common(c, l);
    if (l->has_turn_number) cond_add_i64(c, "turn_number", l->turn_number);
    if (l->temporal_scope) cond_add_str(c, "temporal_scope", l->temporal_scope);
    if (l->condition) cond_add_cond(c, "condition", l->condition);
    return c;
}

/* build_state: variant 7 — state / energy_state / state_change */
Condition *build_state(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_STATE;
    cond_copy_common(c, l);
    if (l->state) cond_add_str(c, "state", l->state);
    if (l->energy_state) cond_add_str(c, "energy_state", l->energy_state);
    return c;
}

/* build_resource: variant 8 — resource_condition / card_blade_condition */
Condition *build_resource(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_RESOURCE;
    cond_copy_common(c, l);
    return c;
}

/* build_abilityfilter: variant 9 — ability_filter_condition
   condition_decoder_gen.rs:1727 maps variant 9 to build_abilityfilter, and
   card.rs `AbilityFilter { common, ability_filter }` adds exactly one field
   beyond ConditionCommon — `ability_filter`, which cond_copy_common already
   carries. The evaluator `eval_ability_filter` (condition.c:1604) was already
   present and unreachable: the decoder used to return NULL here, so the whole
   condition was silently dropped and the gate became vacuously true. */
Condition *build_abilityfilter(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_ABILITY_FILTER;
    cond_copy_common(c, l);
    return c;
}

/* build_scorethreshold: variant 10 — score_threshold_condition */
Condition *build_scorethreshold(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_SCORE_THRESHOLD;
    cond_copy_common(c, l);
    return c;
}

/* build_choice: variant 11 — choice_condition / position_change_condition */
Condition *build_choice(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_CHOICE;
    cond_copy_common(c, l);
    if (l->options && l->n_options > 0)
        cond_add_effect_array(c, "options", l->options, l->n_options);
    return c;
}

/* build_complex: variant 12 — complex_condition */
Condition *build_complex(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_COMPLEX;
    cond_copy_common(c, l);
    if (l->cause) cond_add_cond(c, "cause", l->cause);
    if (l->effect) {
        /* Store effect as a special field — wrap in a Condition-like struct for storage */
        if (c->n_fields < RB_MAX_COND_FIELD) {
            CondField *f = &c->fields[c->n_fields];
            f->key = rb_vm_strdup("effect");
            f->v.tag = RB_TAG_OBJVAR;
            f->v.cond = (Condition *)l->effect; /* cast for storage */
            c->n_fields++;
        }
    }
    return c;
}

/* build_positioncond: variant 13 — position_condition
   condition_decoder_gen.rs:1731 maps variant 13 to build_positioncond, and
   card.rs `PositionCond { common }` has no field beyond ConditionCommon.
   `eval_position` (condition.c:1608) already existed but was unreachable. */
Condition *build_positioncond(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_POSITION;
    cond_copy_common(c, l);
    return c;
}

/* build_opponentchoice: variant 14 — opponent_choice_condition */
Condition *build_opponentchoice(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_OPPONENT_CHOICE;
    cond_copy_common(c, l);
    return c;
}

/* build_opponentlivesuccess: variant 15 — opponent_live_success */
Condition *build_opponentlivesuccess(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_OPPONENT_LIVE_SUCCESS;
    cond_copy_common(c, l);
    return c;
}

/* build_noexcessheart: variant 16 — no_excess_heart */
Condition *build_noexcessheart(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_NO_EXCESS_HEART;
    cond_copy_common(c, l);
    return c;
}

/* build_alwaystrue: variant 17 — otherwise / action_success / custom */
Condition *build_alwaystrue(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_ALWAYS_TRUE;
    cond_copy_common(c, l);
    return c;
}

/* build_anyof: variant 18 — any_of_condition */
Condition *build_anyof(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_ANY_OF;
    cond_copy_common(c, l);
    if (l->any_of && l->n_any_of > 0) cond_add_str_array(c, "any_of", l->any_of, l->n_any_of);
    return c;
}

/* build_allrevealedmatchheartcolor: variant 19 — all_revealed_match_heart_color */
Condition *build_allrevealedmatchheartcolor(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_ALL_REVEALED;
    cond_copy_common(c, l);
    return c;
}

/* resolver.rs:403 and :516 — `cond.get_positions_characters().is_none()`.
   Returns 1 when the condition carries the field, 0 when it does not. Rust's
   `is_none()` is false for a present-but-empty list, but the decoder only
   emits the field when it holds at least one entry (cond_add_str_array is
   gated on n > 0, as it is for every other list field here), and an empty
   positions_characters states no requirement, so the two agree.

   Defined in this file rather than beside its siblings in src/core/card.c
   because that file belongs to another agent; the forward declaration sits in
   resolver.c with the other rb_condition_get_* prototypes. */
int rb_condition_get_positions_characters(const Condition *c) {
    if (!c) return 0;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, "positions_characters"))
            return c->fields[i].v.tag != RB_TAG_NULL;
    return 0;
}

/* ── decode_condition_field: typed wire-shape dispatch ────────────────────
   Rust's condition_decoder_gen.rs emits a closed set of ConditionCommon /
   variant field names. A linear 90-arm strcmp chain used to run on EVERY field
   of EVERY decoded condition, with 80 near-identical decode bodies copy-pasted.
   The wire key is resolved once through a sorted descriptor table into a typed
   (shape, ConditionLocals slot) pair; six shared readers handle the 80 regular
   fields and only the 10 exceptional shapes stay bespoke.
   T7: any_location, activated_this_turn, paid_cost_this_turn, text and
   trigger_event are ConditionCommon fields in Rust (debug_conditions is a
   default feature); naming them here instead of falling through to the
   catch-all keeps their payloads from being silently dropped. */
typedef enum {
    CDF_OPT_STR,        /* char *s:                 STR -> strdup, NULL -> NULL */
    CDF_OPT_BOOL,       /* int v; int has_v:        TRUE/FALSE/NULL */
    CDF_OPT_INT,        /* int v; int has_v:        I64/NULL */
    CDF_OPT_OP,         /* int op; int has_op:      STR -> rb_parse_operator, NULL */
    CDF_OPT_STR_ARRAY,  /* char **v; int n_v:       ARRAY of nullable STR, NULL */
    CDF_OPT_COND,       /* Condition *c:            NULL / OBJVAR */
    CDF_CUSTOM          /* off = RbCondCustom id */
} RbCondWireShape;

typedef enum {
    CDC_CONDITIONS, CDC_DISTINCT, CDC_EFFECT, CDC_OPTIONS,
    CDC_POSITIONS_CHARACTERS, CDC_SUB_CHECKS, CDC_TEXT,
    CDC_TRIGGER_EVENT, CDC_TYPE, CDC_VALUES
} RbCondCustom;

typedef struct {
    const char *wire;
    uint16_t kind;     /* RbCondWireShape */
    uint16_t off;      /* offsetof(ConditionLocals, ...) or RbCondCustom */
    uint16_t aux_off;  /* offsetof(..., has_*) / n_*; 0 when unused */
} RbCondFieldSpec;

#define CFS(K, F, A) { #K, CDF_##K, (uint16_t)offsetof(ConditionLocals, F), (uint16_t)offsetof(ConditionLocals, A) }
#define CFS1(K, F)   { #K, CDF_##K, (uint16_t)offsetof(ConditionLocals, F), 0 }

/* Sorted by ASCII byte order for binary search (mirrors Rust's generated
   decoder name table). `make regen-check` does not own this table: Rust's
   condition field vocabulary is fixed by ConditionCommon + the 22 variants. */
static const RbCondFieldSpec rb_cond_field_specs[] = {
    { "ability_filter", CDF_OPT_STR, (uint16_t)offsetof(ConditionLocals, ability_filter), 0 },
    CFS(OPT_STR_ARRAY, ability_filter_triggers, n_ability_filter_triggers),
    CFS1(OPT_STR, action_reference),
    CFS(OPT_BOOL, activated_this_turn, has_activated_this_turn),
    CFS1(OPT_STR, activation_position),
    CFS1(OPT_STR, aggregate),
    CFS(OPT_BOOL, all, has_all),
    CFS(OPT_BOOL, all_areas, has_all_areas),
    CFS(OPT_BOOL, all_members, has_all_members),
    CFS(OPT_BOOL, any_location, has_any_location),
    CFS(OPT_STR_ARRAY, any_of, n_any_of),
    CFS(OPT_BOOL, appearance, has_appearance),
    CFS1(OPT_STR, appearance_source),
    CFS1(OPT_STR, area_direction),
    CFS1(OPT_STR, baton_touch_source),
    CFS(OPT_BOOL, baton_touch_trigger, has_baton_touch_trigger),
    CFS(OPT_BOOL, blade_greater_than_all, has_blade_greater_than_all),
    CFS(OPT_INT, blade_limit, has_blade_limit),
    CFS(OPT_OP, blade_limit_operator, has_blade_limit_operator),
    CFS(OPT_BOOL, cache, has_cache),
    CFS(OPT_STR_ARRAY, card_names, n_card_names),
    CFS1(OPT_STR, card_property),
    CFS1(OPT_STR, card_type),
    CFS1(OPT_COND, cause),
    CFS(OPT_STR_ARRAY, characters, n_characters),
    CFS(OPT_BOOL, check_self, has_check_self),
    CFS1(OPT_STR, comparison_source),
    CFS1(OPT_STR, comparison_target),
    CFS1(OPT_STR, comparison_type),
    CFS1(OPT_COND, condition),
    { "conditions", CDF_CUSTOM, (uint16_t)CDC_CONDITIONS, 0 },
    CFS(OPT_INT, cost_limit, has_cost_limit),
    CFS(OPT_OP, cost_limit_operator, has_cost_limit_operator),
    CFS1(OPT_STR, cost_reference_character),
    CFS(OPT_OP, cost_reference_operator, has_cost_reference_operator),
    CFS(OPT_INT, cost_total, has_cost_total),
    CFS(OPT_OP, cost_total_operator, has_cost_total_operator),
    CFS(OPT_INT, count, has_count),
    CFS(OPT_BOOL, delta, has_delta),
    CFS1(OPT_STR, destination),
    { "distinct", CDF_CUSTOM, (uint16_t)CDC_DISTINCT, 0 },
    { "effect", CDF_CUSTOM, (uint16_t)CDC_EFFECT, 0 },
    CFS(OPT_BOOL, energy_placed, has_energy_placed),
    CFS1(OPT_STR, energy_state),
    CFS(OPT_STR_ARRAY, exclude_characters, n_exclude_characters),
    CFS(OPT_STR_ARRAY, exclude_group_names, n_exclude_group_names),
    CFS(OPT_BOOL, exclude_self, has_exclude_self),
    CFS1(OPT_STR, from_state),
    CFS(OPT_STR_ARRAY, group_names, n_group_names),
    CFS1(OPT_STR, group_reference),
    CFS(OPT_STR_ARRAY, heart_colors, n_heart_colors),
    CFS1(OPT_STR, heart_source),
    CFS1(OPT_STR, heart_type),
    CFS1(OPT_STR, location),
    CFS(OPT_STR_ARRAY, locations, n_locations),
    CFS(OPT_INT, min_baton_touch_count, has_min_baton_touch_count),
    CFS1(OPT_STR, movement),
    CFS(OPT_BOOL, negation, has_negation),
    CFS(OPT_BOOL, no_excess_heart, has_no_excess_heart),
    { "operator", CDF_OPT_STR, (uint16_t)offsetof(ConditionLocals, cond_operator), 0 },
    { "options", CDF_CUSTOM, (uint16_t)CDC_OPTIONS, 0 },
    CFS(OPT_BOOL, original_value, has_original_value),
    CFS(OPT_BOOL, paid_cost_this_turn, has_paid_cost_this_turn),
    CFS1(OPT_STR, phase),
    CFS1(OPT_STR, phase_target),
    CFS1(OPT_STR, position),
    CFS1(OPT_STR, position_compare),
    { "positions_characters", CDF_CUSTOM, (uint16_t)CDC_POSITIONS_CHARACTERS, 0 },
    CFS1(OPT_STR, reference_card),
    CFS(OPT_BOOL, require_position_cards, has_require_position_cards),
    CFS1(OPT_STR, resource_type),
    CFS(OPT_BOOL, same_name, has_same_name),
    CFS1(OPT_STR, scope),
    CFS(OPT_BOOL, self_effect_only, has_self_effect_only),
    CFS(OPT_BOOL, self_target, has_self_target),
    /* shuffle (condition_decoder_gen.rs:197, read_bool_value) is a
       ConditionCommon field (card.rs `pub shuffle: Option<bool>`) carrying the
       location_condition "shuffle all waitroom members under deck" flag. */
    CFS(OPT_BOOL, shuffle, has_shuffle),
    CFS1(OPT_STR, source),
    CFS1(OPT_STR, state),
    { "sub_checks", CDF_CUSTOM, (uint16_t)CDC_SUB_CHECKS, 0 },
    CFS1(OPT_STR, target),
    CFS1(OPT_STR, temporal),
    CFS1(OPT_STR, temporal_scope),
    { "text", CDF_CUSTOM, (uint16_t)CDC_TEXT, 0 },
    CFS1(OPT_STR, to_state),
    { "trigger_event", CDF_CUSTOM, (uint16_t)CDC_TRIGGER_EVENT, 0 },
    CFS(OPT_INT, turn_number, has_turn_number),
    { "type", CDF_CUSTOM, (uint16_t)CDC_TYPE, 0 },
    CFS1(OPT_STR, unit),
    { "values", CDF_CUSTOM, (uint16_t)CDC_VALUES, 0 },
    CFS(OPT_BOOL, yell_trigger, has_yell_trigger),
};
#undef CFS
#undef CFS1

static const RbCondFieldSpec *cond_field_spec(const char *key) {
    if (!key) return NULL;
    int lo = 0, hi = (int)(sizeof(rb_cond_field_specs) / sizeof(rb_cond_field_specs[0])) - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(key, rb_cond_field_specs[mid].wire);
        if (cmp == 0) return &rb_cond_field_specs[mid];
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return NULL;
}

static int cond_rd_opt_str(Rdr *r, uint8_t tag, char **dst) {
    if (tag == RB_TAG_STR) {
        uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0;
        *dst = rb_vm_strdup(rb_get_string(idx));
    } else if (tag == RB_TAG_NULL) {
        *dst = NULL;
    } else return 0;
    return 1;
}

static int cond_rd_opt_bool(Rdr *r, uint8_t tag, int *val, int *has) {
    if (tag == RB_TAG_TRUE)      { *val = 1; *has = 1; }
    else if (tag == RB_TAG_FALSE){ *val = 0; *has = 1; }
    else if (tag == RB_TAG_NULL) { *has = 0; }
    else return 0;
    return 1;
}

static int cond_rd_opt_int(Rdr *r, uint8_t tag, int *val, int *has) {
    if (tag == RB_TAG_I64) {
        int64_t v; if (!rb_vm_rd_int(r, &v)) return 0;
        *val = (int)v; *has = 1;
    } else if (tag == RB_TAG_NULL) {
        *has = 0;
    } else return 0;
    return 1;
}

static int cond_rd_opt_op(Rdr *r, uint8_t tag, int *val, int *has) {
    if (tag == RB_TAG_STR) {
        uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0;
        *val = rb_parse_operator(rb_get_string(idx)); *has = 1;
    } else if (tag == RB_TAG_NULL) {
        *has = 0;
    } else return 0;
    return 1;
}

static int cond_rd_opt_str_array(Rdr *r, uint8_t tag, char ***dst, int *out_n) {
    if (tag == RB_TAG_NULL) return 1;
    if (tag != RB_TAG_ARRAY) return 0;
    uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
    char **arr = (char **)malloc(sizeof(char*) * n);
    if (!arr) return 0;
    *dst = arr;
    *out_n = (int)n;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
        if (st == RB_TAG_STR) {
            uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0;
            arr[i] = rb_vm_strdup(rb_get_string(idx));
        } else arr[i] = NULL;
    }
    return 1;
}

static int cond_rd_opt_cond(Rdr *r, uint8_t tag, Condition **dst) {
    /* action_reference (condition_decoder_gen.rs:127, read_arc_str_value) is a
       ConditionCommon field, so every variant receives it. It is not inert:
       compound/conditional_on.rs:50-54 uses it to test `resolver.last_action_result`
       instead of evaluating the condition. Decoding it into the condition is
       the decoder's half; compound.c:487-488 is the consumer half. */
    if (tag == RB_TAG_NULL) { *dst = NULL; return 1; }
    if (tag == RB_TAG_OBJVAR) { *dst = rb_vm_read_condition(r); return 1; }
    return 0;
}

static int decode_condition_field(Rdr *r, const char *key, ConditionLocals *l) {
    uint8_t tag;
    if (!rb_vm_rd_u8(r, &tag)) return 0;
    const RbCondFieldSpec *spec = cond_field_spec(key);
    if (!spec) {
        rb_note_decode_fallback(r->ability, "condition_field", key ? key : "<invalid>");
        rb_vm_skip_value(r, tag);
        return 1;
    }
    char *base = (char *)l;
    switch (spec->kind) {
        case CDF_OPT_STR:       return cond_rd_opt_str(r, tag, (char **)(base + spec->off));
        case CDF_OPT_BOOL:      return cond_rd_opt_bool(r, tag, (int *)(base + spec->off), (int *)(base + spec->aux_off));
        case CDF_OPT_INT:       return cond_rd_opt_int(r, tag, (int *)(base + spec->off), (int *)(base + spec->aux_off));
        case CDF_OPT_OP:        return cond_rd_opt_op(r, tag, (int *)(base + spec->off), (int *)(base + spec->aux_off));
        case CDF_OPT_STR_ARRAY: return cond_rd_opt_str_array(r, tag, (char ***)(base + spec->off), (int *)(base + spec->aux_off));
        case CDF_OPT_COND:      return cond_rd_opt_cond(r, tag, (Condition **)(base + spec->off));
        case CDF_CUSTOM:        break;
    }
    switch ((RbCondCustom)spec->off) {
    case CDC_CONDITIONS:
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->conditions = (Condition **)malloc(sizeof(Condition*) * n);
            l->n_conditions = (int)n;
            for (uint32_t i = 0; i < n; i++)
                l->conditions[i] = rb_vm_read_condition(r);
            return 1;
        }
        return 0;
    case CDC_DISTINCT:
        if (tag == RB_TAG_NULL) { l->distinct = NULL; return 1; }
        if (tag == RB_TAG_TRUE) { l->distinct = rb_vm_strdup("true"); return 1; }
        if (tag == RB_TAG_FALSE) { l->distinct = rb_vm_strdup("false"); return 1; }
        if (tag == RB_TAG_STR) {
            uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0;
            l->distinct = rb_vm_strdup(rb_get_string(idx));
            return 1;
        }
        return 0;
    case CDC_EFFECT:
        if (tag == RB_TAG_NULL) { l->effect = NULL; return 1; }
        if (tag == RB_TAG_OBJVAR) { l->effect = rb_vm_decode_effect_body(r); return 1; }
        return 0;
    case CDC_OPTIONS:
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->options = (AbilityEffect **)malloc(sizeof(AbilityEffect*) * n);
            l->n_options = (int)n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_OBJVAR) { l->options[i] = rb_vm_decode_effect_body(r); }
                else { rb_vm_skip_value(r, st); l->options[i] = NULL; }
            }
            return 1;
        }
        return 0;
    case CDC_POSITIONS_CHARACTERS: {
        if (tag == RB_TAG_NULL) return 1;
        if (tag != RB_TAG_ARRAY) return 0;
        uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
        l->positions_characters = (char **)calloc(n ? n : 1, sizeof(char*));
        if (!l->positions_characters) return 0;
        l->n_positions_characters = (int)n;
        for (uint32_t i = 0; i < n; i++) {
            /* vm.rs:630-631 reads the tag of EACH ELEMENT here before deciding
               whether it is an object; RB_TAG_ARRAY was already established
               above. A non-object element is skipped and its slot kept NULL
               (fail-closed: the evaluator rejects NULL entries rather than
               shrinking the all-entries conjunction). */
            uint8_t etag; if (!rb_vm_rd_u8(r, &etag)) return 0;
            if (etag != RB_TAG_OBJECT && etag != RB_TAG_OBJVAR) {
                if (!rb_vm_skip_value(r, etag)) return 0;
                l->positions_characters[i] = NULL;
                continue;
            }
            if (etag == RB_TAG_OBJVAR) { uint8_t vb; if (!rb_vm_rd_u8(r, &vb)) return 0; }
            uint32_t ocount; if (!rb_vm_rd_len(r, &ocount)) return 0;
            char buf[512];
            size_t blen = 0;
            int emitted = 0, overflow = 0;
            buf[0] = 0;
            for (uint32_t j = 0; j < ocount; j++) {
                uint32_t kidx; if (!rb_vm_rd_idx(r, &kidx)) return 0;
                const char *kstr = rb_get_string(kidx);
                uint8_t vtag; if (!rb_vm_rd_u8(r, &vtag)) return 0;
                int is_pos = kstr && !strcmp(kstr, "position");
                int is_chr = kstr && !strcmp(kstr, "character");
                if (!is_pos && !is_chr) { if (!rb_vm_skip_value(r, vtag)) return 0; continue; }
                const char *val = NULL;
                if (vtag == RB_TAG_STR) {
                    uint32_t sidx; if (!rb_vm_rd_idx(r, &sidx)) return 0;
                    val = rb_get_string(sidx);
                } else if (vtag == RB_TAG_NULL) {
                    val = "";    /* Rust: read_string_value().unwrap_or_default() */
                } else {
                    /* Rust's read_string_value returns None without consuming
                       non-STR/NULL payloads; consume here to keep stream aligned. */
                    if (!rb_vm_skip_value(r, vtag)) return 0;
                }
                if (!val) val = "";
                if (!overflow) {
                    int w = snprintf(buf + blen, sizeof(buf) - blen, "%s\"%s\":\"%s\"",
                                     emitted ? "," : "",
                                     is_pos ? "position" : "character", val);
                    if (w < 0 || (size_t)w >= sizeof(buf) - blen) { buf[blen] = 0; overflow = 1; }
                    else blen += (size_t)w;
                }
                emitted++;
            }
            /* Separator counts written pairs; an oversized entry is stored NULL
               rather than truncated into a wrong requirement. */
            l->positions_characters[i] = overflow ? NULL : rb_vm_strdup(buf);
        }
        return 1;
    }
    case CDC_SUB_CHECKS:
        if (tag == RB_TAG_NULL) { l->sub_checks = NULL; return 1; }
        if (tag == RB_TAG_OBJVAR || tag == RB_TAG_OBJECT) {
            /* Serialize as JSON-like string */
            char buf[512]; buf[0] = 0;
            uint8_t obtag = tag;
            if (obtag == RB_TAG_OBJVAR) { uint8_t vb; if (!rb_vm_rd_u8(r, &vb)) return 0; }
            uint32_t ocount; if (!rb_vm_rd_len(r, &ocount)) return 0;
            strcat(buf, "{");
            for (uint32_t j = 0; j < ocount; j++) {
                uint32_t kidx; if (!rb_vm_rd_idx(r, &kidx)) return 0;
                const char *kstr = rb_get_string(kidx);
                uint8_t vtag; if (!rb_vm_rd_u8(r, &vtag)) return 0;
                char fbuf[128]; snprintf(fbuf, sizeof(fbuf), "%s\"%s\":%d", j>0?",":"", kstr, vtag);
                if (strlen(buf) + strlen(fbuf) < sizeof(buf)-1) strcat(buf, fbuf);
                rb_vm_skip_value(r, vtag);
            }
            strcat(buf, "}");
            l->sub_checks = rb_vm_strdup(buf);
            return 1;
        }
        return 0;
    case CDC_TEXT:
        /* Rust: `#[cfg(debug_conditions)] text: Option<String>` read with
         * read_string_value — NULL and a non-string both yield None. */
        if (tag == RB_TAG_STR) {
            uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0;
            l->text = rb_vm_strdup(rb_get_string(idx));
            return 1;
        }
        if (tag == RB_TAG_NULL) return 1;
        rb_vm_skip_value(r, tag);
        return 1;
    case CDC_TRIGGER_EVENT:
        /* Rust: `#[cfg(debug_conditions)] trigger_event: Option<Box<TriggerEvent>>`.
         * The C has no TriggerEvent struct; a nested Condition under the same
         * key is the carrier the live mirror (rb_vm_read_condition_fields) already
         * produces, so the typed path and the mirror agree on the value either
         * way. Rust's TriggerEvent reader names 20 of the 24 corpus sub-keys
         * and skip_values the rest, so this is a strict superset. */
        if (tag == RB_TAG_OBJVAR) { l->trigger_event = rb_vm_read_condition(r); return 1; }
        if (tag == RB_TAG_OBJECT) { l->trigger_event = rb_vm_read_condition_fields(r, 0xFF); return 1; }
        if (tag == RB_TAG_NULL) return 1;
        rb_vm_skip_value(r, tag);
        return 1;
    case CDC_TYPE:
        rb_vm_skip_value(r, tag);
        return 1;
    case CDC_VALUES:
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->values = (uint8_t *)malloc(sizeof(uint8_t) * n);
            l->n_values = (int)n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->values[i] = (uint8_t)v; }
                else { rb_vm_skip_value(r, st); l->values[i] = 0; }
            }
            return 1;
        }
        return 0;
    }
    return 0;
}

/* ── rb_decode_condition_direct: direct decoder for TAG_OBJECT_VARIANT conditions ──
   Mirrors Rust rb_decode_condition_direct. Reads variant byte, then all fields into
   ConditionLocals, then dispatches to the appropriate build_* function. */
/* build_stagemembersshareheartcolour: variant 20 --
   stage_members_share_heart_colour (condition_decoder_gen.rs:1899-1905, mapped
   at :2093 -> build_stagemembersshareheartcolour). Carries no variant-specific
   field: target / group_names / count all ride ConditionCommon, which
   cond_copy_common writes. The evaluator is
   condition.c:eval_stage_members_share_heart_colour. */
Condition *build_stagemembersshareheartcolour(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_STAGE_MEMBERS_SHARE;
    cond_copy_common(c, l);
    return c;
}

/* build_unsupported: variant 21 -- Condition::Unsupported
   (condition_decoder_gen.rs:2094). The evaluator scores it FALSE
   (condition.rs:495-497 and again at :559). Carries no field beyond
   ConditionCommon -- card.rs's `Unsupported { common }` is exactly that. */
Condition *build_unsupported(const ConditionLocals *l) {
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = RB_COND_UNSUPPORTED;
    cond_copy_common(c, l);
    return c;
}

Condition *rb_decode_condition_direct(Rdr *r, uint8_t variant) {
    uint32_t count;
    if (!rb_vm_rd_len(r, &count)) return NULL;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(ConditionLocals, l_heap);
    if (!l_heap) return NULL;
#define l (*l_heap)
#else
    ConditionLocals l;
#endif
    memset(&l, 0, sizeof(l));
    for (uint32_t i = 0; i < count; i++) {
        uint32_t kidx; if (!rb_vm_rd_idx(r, &kidx)) return NULL;
        const char *key = rb_get_string(kidx);
        if (!decode_condition_field(r, key, &l)) return NULL;
    }
    switch (variant) {
        case 0: return build_compound(&l);
        case 1: return build_location(&l);
        case 2: return build_comparison(&l);
        case 3: return build_movement(&l);
        case 4: return build_group(&l);
        case 5: return build_appearance(&l);
        case 6: return build_temporal(&l);
        case 7: return build_state(&l);
        case 8: return build_resource(&l);
        case 9: return build_abilityfilter(&l);
        case 10: return build_scorethreshold(&l);
        case 11: return build_choice(&l);
        case 12: return build_complex(&l);
        case 13: return build_positioncond(&l);
        case 14: return build_opponentchoice(&l);
        case 15: return build_opponentlivesuccess(&l);
        case 16: return build_noexcessheart(&l);
        case 17: return build_alwaystrue(&l);
        case 18: return build_anyof(&l);
        case 19: return build_allrevealedmatchheartcolor(&l);
        /* condition_decoder_gen.rs:2093-2094 -- variant 20 is
           StageMembersShareHeartColour, variant 21 is Unsupported. The C used
           to decode 20 as Unsupported because its enum stopped at 19; the enum
           now names both. */
        case 20: return build_stagemembersshareheartcolour(&l);
        case 21: return build_unsupported(&l);
        default: {
            char value[16];
            snprintf(value, sizeof(value), "%u", variant);
            rb_note_decode_fallback(r->ability, "condition_variant", value);
            return NULL;
        }
    }
#ifdef RB_PROFILE_TIGHT
#undef l
#endif
}
