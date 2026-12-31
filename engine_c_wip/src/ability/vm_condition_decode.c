/* vm_condition_decode.c — ConditionLocals + generated-style condition decoder
   Split from vm.c (R3). Behaviour-preserving extraction. */

#include "vm_internal.h"
#include "rabuka_internal.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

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

/* ── decode_condition_field: read one field from bytecode into locals ── */
static int decode_condition_field(Rdr *r, const char *key, ConditionLocals *l) {
    uint8_t tag;
    if (!rb_vm_rd_u8(r, &tag)) return 0;

    if (strcmp(key, "ability_filter") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->ability_filter = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->ability_filter = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "ability_filter_triggers") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->ability_filter_triggers = malloc(sizeof(char*) * n);
            l->n_ability_filter_triggers = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->ability_filter_triggers[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->ability_filter_triggers[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    /* action_reference (condition_decoder_gen.rs:127, read_arc_str_value) is a
       ConditionCommon field, so every variant receives it. It is not inert:
       compound/conditional_on.rs:50-54 uses it to test `resolver.last_action_result`
       instead of evaluating the condition. Decoding it into the condition is the
       decoder's half; compound.c:487-488 is the consumer half and still ignores it. */
    if (strcmp(key, "action_reference") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->action_reference = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->action_reference = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "activation_position") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->activation_position = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->activation_position = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "aggregate") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->aggregate = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->aggregate = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "all") == 0) {
        if (tag == RB_TAG_TRUE) { l->all = 1; l->has_all = 1; }
        else if (tag == RB_TAG_FALSE) { l->all = 0; l->has_all = 1; }
        else if (tag == RB_TAG_NULL) { l->has_all = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "all_areas") == 0) {
        if (tag == RB_TAG_TRUE) { l->all_areas = 1; l->has_all_areas = 1; }
        else if (tag == RB_TAG_FALSE) { l->all_areas = 0; l->has_all_areas = 1; }
        else if (tag == RB_TAG_NULL) { l->has_all_areas = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "all_members") == 0) {
        if (tag == RB_TAG_TRUE) { l->all_members = 1; l->has_all_members = 1; }
        else if (tag == RB_TAG_FALSE) { l->all_members = 0; l->has_all_members = 1; }
        else if (tag == RB_TAG_NULL) { l->has_all_members = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "any_of") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->any_of = malloc(sizeof(char*) * n);
            l->n_any_of = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->any_of[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->any_of[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "appearance") == 0) {
        if (tag == RB_TAG_TRUE) { l->appearance = 1; l->has_appearance = 1; }
        else if (tag == RB_TAG_FALSE) { l->appearance = 0; l->has_appearance = 1; }
        else if (tag == RB_TAG_NULL) { l->has_appearance = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "appearance_source") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->appearance_source = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->appearance_source = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "area_direction") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->area_direction = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->area_direction = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "baton_touch_source") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->baton_touch_source = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->baton_touch_source = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "baton_touch_trigger") == 0) {
        if (tag == RB_TAG_TRUE) { l->baton_touch_trigger = 1; l->has_baton_touch_trigger = 1; }
        else if (tag == RB_TAG_FALSE) { l->baton_touch_trigger = 0; l->has_baton_touch_trigger = 1; }
        else if (tag == RB_TAG_NULL) { l->has_baton_touch_trigger = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "blade_greater_than_all") == 0) {
        if (tag == RB_TAG_TRUE) { l->blade_greater_than_all = 1; l->has_blade_greater_than_all = 1; }
        else if (tag == RB_TAG_FALSE) { l->blade_greater_than_all = 0; l->has_blade_greater_than_all = 1; }
        else if (tag == RB_TAG_NULL) { l->has_blade_greater_than_all = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "blade_limit") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->blade_limit = (int)v; l->has_blade_limit = 1; }
        else if (tag == RB_TAG_NULL) { l->has_blade_limit = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "blade_limit_operator") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->blade_limit_operator = rb_parse_operator(rb_get_string(idx)); l->has_blade_limit_operator = 1; }
        else if (tag == RB_TAG_NULL) { l->has_blade_limit_operator = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cache") == 0) {
        if (tag == RB_TAG_TRUE) { l->cache = 1; l->has_cache = 1; }
        else if (tag == RB_TAG_FALSE) { l->cache = 0; l->has_cache = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cache = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "card_names") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->card_names = malloc(sizeof(char*) * n);
            l->n_card_names = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->card_names[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->card_names[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "card_property") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->card_property = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->card_property = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "card_type") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->card_type = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->card_type = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cause") == 0) {
        if (tag == RB_TAG_NULL) { l->cause = NULL; return 1; }
        if (tag == RB_TAG_OBJVAR) { l->cause = rb_vm_read_condition(r); return 1; }
        return 0;
    }
    if (strcmp(key, "characters") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->characters = malloc(sizeof(char*) * n);
            l->n_characters = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->characters[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->characters[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "check_self") == 0) {
        if (tag == RB_TAG_TRUE) { l->check_self = 1; l->has_check_self = 1; }
        else if (tag == RB_TAG_FALSE) { l->check_self = 0; l->has_check_self = 1; }
        else if (tag == RB_TAG_NULL) { l->has_check_self = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "comparison_source") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->comparison_source = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->comparison_source = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "comparison_target") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->comparison_target = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->comparison_target = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "comparison_type") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->comparison_type = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->comparison_type = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "condition") == 0) {
        if (tag == RB_TAG_NULL) { l->condition = NULL; return 1; }
        if (tag == RB_TAG_OBJVAR) { l->condition = rb_vm_read_condition(r); return 1; }
        return 0;
    }
    if (strcmp(key, "conditions") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->conditions = malloc(sizeof(Condition*) * n);
            l->n_conditions = n;
            for (uint32_t i = 0; i < n; i++) {
                Condition *sub = rb_vm_read_condition(r);
                l->conditions[i] = sub;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "cost_limit") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->cost_limit = (int)v; l->has_cost_limit = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cost_limit = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cost_limit_operator") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->cost_limit_operator = rb_parse_operator(rb_get_string(idx)); l->has_cost_limit_operator = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cost_limit_operator = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cost_reference_character") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->cost_reference_character = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->cost_reference_character = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cost_reference_operator") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->cost_reference_operator = rb_parse_operator(rb_get_string(idx)); l->has_cost_reference_operator = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cost_reference_operator = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cost_total") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->cost_total = (int)v; l->has_cost_total = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cost_total = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "cost_total_operator") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->cost_total_operator = rb_parse_operator(rb_get_string(idx)); l->has_cost_total_operator = 1; }
        else if (tag == RB_TAG_NULL) { l->has_cost_total_operator = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "count") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->count = (int)v; l->has_count = 1; }
        else if (tag == RB_TAG_NULL) { l->has_count = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "delta") == 0) {
        if (tag == RB_TAG_TRUE) { l->delta = 1; l->has_delta = 1; }
        else if (tag == RB_TAG_FALSE) { l->delta = 0; l->has_delta = 1; }
        else if (tag == RB_TAG_NULL) { l->has_delta = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "destination") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->destination = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->destination = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "distinct") == 0) {
        if (tag == RB_TAG_NULL) { l->distinct = NULL; return 1; }
        if (tag == RB_TAG_TRUE) { l->distinct = rb_vm_strdup("true"); return 1; }
        if (tag == RB_TAG_FALSE) { l->distinct = rb_vm_strdup("false"); return 1; }
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->distinct = rb_vm_strdup(rb_get_string(idx)); return 1; }
        return 0;
    }
    if (strcmp(key, "effect") == 0) {
        if (tag == RB_TAG_NULL) { l->effect = NULL; return 1; }
        if (tag == RB_TAG_OBJVAR) { l->effect = rb_vm_decode_effect_body(r); return 1; }
        return 0;
    }
    if (strcmp(key, "energy_placed") == 0) {
        if (tag == RB_TAG_TRUE) { l->energy_placed = 1; l->has_energy_placed = 1; }
        else if (tag == RB_TAG_FALSE) { l->energy_placed = 0; l->has_energy_placed = 1; }
        else if (tag == RB_TAG_NULL) { l->has_energy_placed = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "energy_state") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->energy_state = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->energy_state = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "exclude_characters") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->exclude_characters = malloc(sizeof(char*) * n);
            l->n_exclude_characters = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->exclude_characters[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->exclude_characters[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "exclude_group_names") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->exclude_group_names = malloc(sizeof(char*) * n);
            l->n_exclude_group_names = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->exclude_group_names[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->exclude_group_names[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "exclude_self") == 0) {
        if (tag == RB_TAG_TRUE) { l->exclude_self = 1; l->has_exclude_self = 1; }
        else if (tag == RB_TAG_FALSE) { l->exclude_self = 0; l->has_exclude_self = 1; }
        else if (tag == RB_TAG_NULL) { l->has_exclude_self = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "from_state") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->from_state = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->from_state = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "group_names") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->group_names = malloc(sizeof(char*) * n);
            l->n_group_names = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->group_names[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->group_names[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "group_reference") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->group_reference = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->group_reference = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "heart_colors") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->heart_colors = malloc(sizeof(char*) * n);
            l->n_heart_colors = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->heart_colors[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->heart_colors[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "heart_source") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->heart_source = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->heart_source = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "heart_type") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->heart_type = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->heart_type = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "location") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->location = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->location = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "locations") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->locations = malloc(sizeof(char*) * n);
            l->n_locations = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->locations[i] = rb_vm_strdup(rb_get_string(idx)); }
                else l->locations[i] = NULL;
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "min_baton_touch_count") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->min_baton_touch_count = (int)v; l->has_min_baton_touch_count = 1; }
        else if (tag == RB_TAG_NULL) { l->has_min_baton_touch_count = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "movement") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->movement = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->movement = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "negation") == 0) {
        if (tag == RB_TAG_TRUE) { l->negation = 1; l->has_negation = 1; }
        else if (tag == RB_TAG_FALSE) { l->negation = 0; l->has_negation = 1; }
        else if (tag == RB_TAG_NULL) { l->has_negation = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "no_excess_heart") == 0) {
        if (tag == RB_TAG_TRUE) { l->no_excess_heart = 1; l->has_no_excess_heart = 1; }
        else if (tag == RB_TAG_FALSE) { l->no_excess_heart = 0; l->has_no_excess_heart = 1; }
        else if (tag == RB_TAG_NULL) { l->has_no_excess_heart = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "operator") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->cond_operator = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->cond_operator = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "options") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->options = malloc(sizeof(AbilityEffect*) * n);
            l->n_options = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_OBJVAR) { l->options[i] = rb_vm_decode_effect_body(r); }
                else { rb_vm_skip_value(r, st); l->options[i] = NULL; }
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "original_value") == 0) {
        if (tag == RB_TAG_TRUE) { l->original_value = 1; l->has_original_value = 1; }
        else if (tag == RB_TAG_FALSE) { l->original_value = 0; l->has_original_value = 1; }
        else if (tag == RB_TAG_NULL) { l->has_original_value = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "phase") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->phase = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->phase = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "phase_target") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->phase_target = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->phase_target = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "position") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->position = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->position = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "position_compare") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->position_compare = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->position_compare = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "positions_characters") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->positions_characters = calloc(n ? n : 1, sizeof(char*));
            if (!l->positions_characters) return 0;
            l->n_positions_characters = (int)n;
            for (uint32_t i = 0; i < n; i++) {
                /* Each element is an object with position + character fields.
                   We serialize it as a JSON-like string for simplicity.

                   vm.rs:630-631 reads the tag of EACH ELEMENT here, before
                   deciding whether it is an object. This branch used to test
                   `tag` instead — but `tag` was already established to be
                   RB_TAG_ARRAY by the test above, so the comparison against
                   RB_TAG_OBJVAR/RB_TAG_OBJECT was dead, every element fell
                   through to `rb_vm_skip_value(r, tag)`, and every entry was stored
                   NULL. The field then decoded with the right length and no
                   payload, and stage_satisfies_positioned_characters
                   (condition.c) rejects a NULL entry, so PL!HS-bp2-026-L could
                   never award its +2 no matter how the board was arranged. */
                uint8_t etag; if (!rb_vm_rd_u8(r, &etag)) return 0;
                if (etag != RB_TAG_OBJECT && etag != RB_TAG_OBJVAR) {
                    /* Rust drops the element (vm.rs:633-634). C keeps the slot
                       and stores NULL instead: dropping would shrink the array,
                       and a half-decoded list must not be able to satisfy the
                       all-entries conjunction by having fewer entries to fail.
                       The evaluator rejects a NULL entry, so this is the
                       fail-closed direction. */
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
                        /* Rust's read_string_value (vm.rs:398-408) returns None
                           for any tag other than NULL/STR WITHOUT consuming the
                           payload. Leaving it unconsumed would desync this
                           reader and corrupt every field after this object, so
                           consume it here and keep the stream aligned. */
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
                /* The separator counts the pairs actually written, not the raw
                   field index, so an unknown key ahead of "position" cannot
                   push a leading comma into the flattened text. An entry too
                   large to flatten is stored NULL rather than truncated: a
                   truncated pair would still parse as a real, wrong
                   requirement, and the evaluator rejects NULL instead. */
                l->positions_characters[i] = overflow ? NULL : rb_vm_strdup(buf);
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "reference_card") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->reference_card = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->reference_card = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "require_position_cards") == 0) {
        if (tag == RB_TAG_TRUE) { l->require_position_cards = 1; l->has_require_position_cards = 1; }
        else if (tag == RB_TAG_FALSE) { l->require_position_cards = 0; l->has_require_position_cards = 1; }
        else if (tag == RB_TAG_NULL) { l->has_require_position_cards = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "resource_type") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->resource_type = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->resource_type = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "same_name") == 0) {
        if (tag == RB_TAG_TRUE) { l->same_name = 1; l->has_same_name = 1; }
        else if (tag == RB_TAG_FALSE) { l->same_name = 0; l->has_same_name = 1; }
        else if (tag == RB_TAG_NULL) { l->has_same_name = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "scope") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->scope = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->scope = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "self_effect_only") == 0) {
        if (tag == RB_TAG_TRUE) { l->self_effect_only = 1; l->has_self_effect_only = 1; }
        else if (tag == RB_TAG_FALSE) { l->self_effect_only = 0; l->has_self_effect_only = 1; }
        else if (tag == RB_TAG_NULL) { l->has_self_effect_only = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "self_target") == 0) {
        if (tag == RB_TAG_TRUE) { l->self_target = 1; l->has_self_target = 1; }
        else if (tag == RB_TAG_FALSE) { l->self_target = 0; l->has_self_target = 1; }
        else if (tag == RB_TAG_NULL) { l->has_self_target = 0; }
        else return 0;
        return 1;
    }
    /* shuffle (condition_decoder_gen.rs:197, read_bool_value) is a ConditionCommon
       field (card.rs `pub shuffle: Option<bool>`) carrying the location_condition
       "shuffle all waitroom members under deck" flag. */
    if (strcmp(key, "shuffle") == 0) {
        if (tag == RB_TAG_TRUE) { l->shuffle = 1; l->has_shuffle = 1; }
        else if (tag == RB_TAG_FALSE) { l->shuffle = 0; l->has_shuffle = 1; }
        else if (tag == RB_TAG_NULL) { l->has_shuffle = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "source") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->source = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->source = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "state") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->state = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->state = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "sub_checks") == 0) {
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
                /* Just store key:tag for simplicity */
                char fbuf[128]; snprintf(fbuf, sizeof(fbuf), "%s\"%s\":%d", j>0?",":"", kstr, vtag);
                if (strlen(buf) + strlen(fbuf) < sizeof(buf)-1) strcat(buf, fbuf);
                rb_vm_skip_value(r, vtag);
            }
            strcat(buf, "}");
            l->sub_checks = rb_vm_strdup(buf);
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "target") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->target = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->target = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "temporal") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->temporal = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->temporal = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "temporal_scope") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->temporal_scope = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->temporal_scope = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "to_state") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->to_state = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->to_state = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "turn_number") == 0) {
        if (tag == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->turn_number = (int)v; l->has_turn_number = 1; }
        else if (tag == RB_TAG_NULL) { l->has_turn_number = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "unit") == 0) {
        if (tag == RB_TAG_STR) { uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return 0; l->unit = rb_vm_strdup(rb_get_string(idx)); }
        else if (tag == RB_TAG_NULL) { l->unit = NULL; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "values") == 0) {
        if (tag == RB_TAG_NULL) return 1;
        if (tag == RB_TAG_ARRAY) {
            uint32_t n; if (!rb_vm_rd_len(r, &n)) return 0;
            l->values = malloc(sizeof(uint8_t) * n);
            l->n_values = n;
            for (uint32_t i = 0; i < n; i++) {
                uint8_t st; if (!rb_vm_rd_u8(r, &st)) return 0;
                if (st == RB_TAG_I64) { int64_t v; if (!rb_vm_rd_int(r, &v)) return 0; l->values[i] = (uint8_t)v; }
                else { rb_vm_skip_value(r, st); l->values[i] = 0; }
            }
            return 1;
        }
        return 0;
    }
    if (strcmp(key, "yell_trigger") == 0) {
        if (tag == RB_TAG_TRUE) { l->yell_trigger = 1; l->has_yell_trigger = 1; }
        else if (tag == RB_TAG_FALSE) { l->yell_trigger = 0; l->has_yell_trigger = 1; }
        else if (tag == RB_TAG_NULL) { l->has_yell_trigger = 0; }
        else return 0;
        return 1;
    }
    /* ── T7: the five keys Rust's ConditionCommon carries and this decoder did
     * not name. Each of them previously fell through to the catch-all below,
     * which calls rb_note_decode_fallback and DROPS the value — a silent
     * wrong-value waiting for the moment somebody wires rb_decode_condition_direct.
     * Rust reads them at condition_decoder_gen.rs:137 (any_location), :25
     * (activated_this_turn), :84 (paid_cost_this_turn), :234 (text) and
     * :25/:168 (trigger_event); all under core/card.rs ConditionCommon.
     *
     * `text` and `trigger_event` are `#[cfg(feature = "debug_conditions")]` in
     * Rust, and debug_conditions IS in engine/Cargo.toml's default features,
     * so an ordinary build has them.
     */
    if (strcmp(key, "any_location") == 0) {
        if (tag == RB_TAG_TRUE) { l->any_location = 1; l->has_any_location = 1; }
        else if (tag == RB_TAG_FALSE) { l->any_location = 0; l->has_any_location = 1; }
        else if (tag == RB_TAG_NULL) { l->has_any_location = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "activated_this_turn") == 0) {
        if (tag == RB_TAG_TRUE) { l->activated_this_turn = 1; l->has_activated_this_turn = 1; }
        else if (tag == RB_TAG_FALSE) { l->activated_this_turn = 0; l->has_activated_this_turn = 1; }
        else if (tag == RB_TAG_NULL) { l->has_activated_this_turn = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "paid_cost_this_turn") == 0) {
        if (tag == RB_TAG_TRUE) { l->paid_cost_this_turn = 1; l->has_paid_cost_this_turn = 1; }
        else if (tag == RB_TAG_FALSE) { l->paid_cost_this_turn = 0; l->has_paid_cost_this_turn = 1; }
        else if (tag == RB_TAG_NULL) { l->has_paid_cost_this_turn = 0; }
        else return 0;
        return 1;
    }
    if (strcmp(key, "text") == 0) {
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
    }
    if (strcmp(key, "trigger_event") == 0) {
        /* Rust: `#[cfg(debug_conditions)] trigger_event: Option<Box<TriggerEvent>>`.
         * The C has no TriggerEvent struct; a nested Condition under the same
         * key is the carrier the live mirror (rb_vm_read_condition_fields, vm.c:404)
         * already produces, so the typed path and the mirror agree on the
         * value either way. Rust's TriggerEvent reader names 20 of the 24
         * sub-keys the corpus carries and skip_values the rest, so keeping all
         * of them here is a strict superset of what Rust retains. */
        if (tag == RB_TAG_OBJVAR) { l->trigger_event = rb_vm_read_condition(r); return 1; }
        if (tag == RB_TAG_OBJECT) { l->trigger_event = rb_vm_read_condition_fields(r, 0xFF); return 1; }
        if (tag == RB_TAG_NULL) return 1;
        rb_vm_skip_value(r, tag);
        return 1;
    }
    if (strcmp(key, "type") == 0) {
        rb_vm_skip_value(r, tag);
        return 1;
    }
    rb_note_decode_fallback(r->ability, "condition_field", key ? key : "<invalid>");
    rb_vm_skip_value(r, tag);
    return 1;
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
