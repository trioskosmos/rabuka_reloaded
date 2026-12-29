/* types.rs port — StepOutput, ValueRef, ZoneSnapshot, AbilityTraceNode,
   EffectPipeline, StepState, ChoiceResult, FullChoice, AbilityError,
   ExecutionContext/LookAndSelectStep helpers.
   Mirrors engine/src/ability/types.rs. */
#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ── Type helpers (ported from engine/src/ability/types.rs) ── */
/* TOMBSTONE (2026-12-29): rb_gained_ability_index had zero callers. */

/* ── Choice lifecycle (Slice 2: owned dynamic typed values) ───────────────
   Every RbChoice string/list field is an owned heap value; NULL == absent. */
void rb_choice_set_str(char **slot, const char *val) {
    if (!slot) return;
    char *dup = (val && val[0]) ? rb_strdup2(val) : NULL;
    if (*slot) rb_free(*slot);
    *slot = dup;
}

void rb_choice_init(RbChoice *ch) {
    if (ch) memset(ch, 0, sizeof(*ch));
}

void rb_choice_free(RbChoice *ch) {
    if (!ch) return;
    rb_free(ch->zone);
    rb_free(ch->card_type);
    rb_free(ch->target);
    rb_free(ch->description);
    rb_free(ch->description_en);
    rb_free(ch->description_ja);
    rb_free(ch->filter_group);
    rb_free(ch->cost_limit_op);
    rb_free(ch->cost_total_op);
    rb_free(ch->target_player_id);
    rb_free(ch->picker);
    rb_free(ch->move_destination);
    rb_free(ch->move_state);
    rb_free(ch->draw_source);
    rb_free(ch->draw_dest);
    rb_free(ch->draw_ctype);
    rb_i16vec_free(&ch->filtered_indices);
    rb_strvec_free(&ch->heart_options);
    rb_strvec_free(&ch->characters);
    rb_i16vec_free(&ch->auto_option_queue_index);
    rb_i16vec_free(&ch->cost_values);
    rb_i16vec_free(&ch->under_hosts);
    memset(ch, 0, sizeof(*ch));
}

void rb_choice_reset(RbChoice *ch) {
    rb_choice_free(ch);
}

void rb_choice_copy(RbChoice *dst, const RbChoice *src) {
    if (!dst || !src || dst == src) return;
    RbChoice tmp = *src; /* scalar fields; owning fields overwritten below */
    tmp.zone = NULL;
    tmp.card_type = NULL;
    tmp.target = NULL;
    tmp.description = NULL;
    tmp.description_en = NULL;
    tmp.description_ja = NULL;
    tmp.filter_group = NULL;
    tmp.cost_limit_op = NULL;
    tmp.cost_total_op = NULL;
    tmp.target_player_id = NULL;
    tmp.picker = NULL;
    tmp.move_destination = NULL;
    tmp.move_state = NULL;
    tmp.draw_source = NULL;
    tmp.draw_dest = NULL;
    tmp.draw_ctype = NULL;
    memset(&tmp.filtered_indices, 0, sizeof(tmp.filtered_indices));
    memset(&tmp.heart_options, 0, sizeof(tmp.heart_options));
    memset(&tmp.characters, 0, sizeof(tmp.characters));
    memset(&tmp.auto_option_queue_index, 0, sizeof(tmp.auto_option_queue_index));
    memset(&tmp.cost_values, 0, sizeof(tmp.cost_values));
    memset(&tmp.under_hosts, 0, sizeof(tmp.under_hosts));
    rb_choice_set_str(&tmp.zone, src->zone);
    rb_choice_set_str(&tmp.card_type, src->card_type);
    rb_choice_set_str(&tmp.target, src->target);
    rb_choice_set_str(&tmp.description, src->description);
    rb_choice_set_str(&tmp.description_en, src->description_en);
    rb_choice_set_str(&tmp.description_ja, src->description_ja);
    rb_choice_set_str(&tmp.filter_group, src->filter_group);
    rb_choice_set_str(&tmp.cost_limit_op, src->cost_limit_op);
    rb_choice_set_str(&tmp.cost_total_op, src->cost_total_op);
    rb_choice_set_str(&tmp.target_player_id, src->target_player_id);
    rb_choice_set_str(&tmp.picker, src->picker);
    rb_choice_set_str(&tmp.move_destination, src->move_destination);
    rb_choice_set_str(&tmp.move_state, src->move_state);
    rb_choice_set_str(&tmp.draw_source, src->draw_source);
    rb_choice_set_str(&tmp.draw_dest, src->draw_dest);
    rb_choice_set_str(&tmp.draw_ctype, src->draw_ctype);
    rb_i16vec_copy(&tmp.filtered_indices, &src->filtered_indices);
    for (int i = 0; i < src->heart_options.n; i++)
        rb_strvec_push_dup(&tmp.heart_options, src->heart_options.v[i]);
    for (int i = 0; i < src->characters.n; i++)
        rb_strvec_push_dup(&tmp.characters, src->characters.v[i]);
    rb_i16vec_copy(&tmp.auto_option_queue_index, &src->auto_option_queue_index);
    rb_i16vec_copy(&tmp.cost_values, &src->cost_values);
    rb_i16vec_copy(&tmp.under_hosts, &src->under_hosts);
    rb_choice_free(dst);
    *dst = tmp;
}

void rb_choice_move(RbChoice *dst, RbChoice *src) {
    if (!dst || !src || dst == src) return;
    rb_choice_free(dst);
    *dst = *src;
    memset(src, 0, sizeof(*src));
}

RbChoice *rb_choice_alloc_copy(const RbChoice *src) {
    RbChoice *p = (RbChoice *)malloc(sizeof(*p));
    if (!p) return NULL;
    memset(p, 0, sizeof(*p));
    if (src) rb_choice_copy(p, src);
    return p;
}

/* Choice::set_description — replace the description field. */
void rb_choice_set_description(RbChoice *ch, const char *desc) {
    if (!ch || !desc) return;
#if RB_FEAT_DESC_TEXT
    rb_choice_set_str(&ch->description, desc);
#else
    (void)ch; (void)desc;
#endif
}

void rb_choice_set_description_en(RbChoice *ch, const char *desc) {
    if (!ch || !desc) return;
#if RB_FEAT_DESC_TEXT
    rb_choice_set_str(&ch->description_en, desc);
#else
    (void)ch; (void)desc;
#endif
}

void rb_choice_set_description_ja(RbChoice *ch, const char *desc) {
    if (!ch || !desc) return;
#if RB_FEAT_DESC_TEXT
    rb_choice_set_str(&ch->description_ja, desc);
#else
    (void)ch; (void)desc;
#endif
}

/* Choice::set_bilingual_descriptions — replace both prompt fields. */
void rb_choice_set_bilingual_descriptions(RbChoice *ch, const char *en, const char *ja) {
    if (!ch) return;
#if RB_FEAT_DESC_TEXT
    if (en) {
        rb_choice_set_str(&ch->description, en);
        rb_choice_set_str(&ch->description_en, en);
    }
    if (ja) rb_choice_set_str(&ch->description_ja, ja);
#else
    (void)en; (void)ja;
#endif
}

/* TOMBSTONE (2026-12-29): the dead StepOutput / AbilityError-to_string layer
   (9 functions + json_append) had zero callers; StepOutput/ValueRef/RbStepState
   are explicitly never wired into the C engine. */

/* ── ValueRef (types.rs:934-970) ────────────────────────────────────── */

void rb_value_ref_init_literal(RbValueRef *ref, int value) {
    memset(ref, 0, sizeof(*ref));
    ref->kind = RB_VR_LITERAL;
    ref->literal_value = value;
}

void rb_value_ref_init_step(RbValueRef *ref, const char *step_id) {
    memset(ref, 0, sizeof(*ref));
    ref->kind = RB_VR_STEP_VALUE;
    strncpy(ref->step_id, step_id ? step_id : "", sizeof(ref->step_id) - 1);
}

void rb_value_ref_init_accepted(RbValueRef *ref, const char *step_id) {
    memset(ref, 0, sizeof(*ref));
    ref->kind = RB_VR_STEP_ACCEPTED;
    strncpy(ref->step_id, step_id ? step_id : "", sizeof(ref->step_id) - 1);
}

void rb_value_ref_init_offset(RbValueRef *ref, const char *step_id, int offset) {
    memset(ref, 0, sizeof(*ref));
    ref->kind = RB_VR_STEP_OFFSET;
    strncpy(ref->step_id, step_id ? step_id : "", sizeof(ref->step_id) - 1);
    ref->offset = offset;
}

const char *rb_value_ref_kind_to_str(RbValueRefKind k) {
    switch (k) {
    case RB_VR_LITERAL:       return "Literal";
    case RB_VR_STEP_VALUE:    return "StepValue";
    case RB_VR_STEP_ACCEPTED: return "StepAccepted";
    case RB_VR_STEP_OFFSET:   return "StepValueOffset";
    }
    return "Literal";
}

const char *rb_value_ref_kind_str(const RbValueRef *ref) {
    return rb_value_ref_kind_to_str(ref ? ref->kind : RB_VR_LITERAL);
}

int rb_value_ref_kind_from_str(const char *s, RbValueRefKind *out) {
    if (!s || !out) return 0;
    if (!strcmp(s, "Literal"))           { *out = RB_VR_LITERAL; return 1; }
    if (!strcmp(s, "StepValue"))         { *out = RB_VR_STEP_VALUE; return 1; }
    if (!strcmp(s, "StepAccepted"))      { *out = RB_VR_STEP_ACCEPTED; return 1; }
    if (!strcmp(s, "StepValueOffset"))   { *out = RB_VR_STEP_OFFSET; return 1; }
    return 0;
}

int rb_value_ref_resolve(const RbValueRef *ref,
                         int (*lookup)(const char *, int *, int *, void *),
                         void *lookup_ctx, int fallback) {
    if (!ref) return fallback;
    switch (ref->kind) {
    case RB_VR_LITERAL:
        return ref->literal_value;
    case RB_VR_STEP_VALUE:
    case RB_VR_STEP_ACCEPTED:
    case RB_VR_STEP_OFFSET: {
        int value = 0, accepted = 0;
        if (!lookup || !lookup(ref->step_id, &value, &accepted, lookup_ctx))
            return fallback;
        if (ref->kind == RB_VR_STEP_ACCEPTED) return accepted ? 1 : 0;
        if (ref->kind == RB_VR_STEP_OFFSET) return value + ref->offset;
        return value;
    }
    }
    return fallback;
}

int rb_value_ref_is_literal(const RbValueRef *ref) {
    return ref && ref->kind == RB_VR_LITERAL;
}

/* TOMBSTONE (2026-12-29): ZoneSnapshot + AbilityTraceNode cluster was a
   self-referential dead island (only internal calls, zero external callers). */

/* TOMBSTONE (2026-12-29): dead EffectPipeline / AbilityError-format /
   ExecutionContext+LookAndSelectStep string converters deleted (0 callers). */

/* ── FullChoice (types.rs::Choice) ──────────────────────────────────── */

void rb_full_choice_set_description(RbFullChoice *ch, const char *desc) {
    if (!ch || !desc) return;
    strncpy(ch->description, desc, sizeof(ch->description) - 1);
}

void rb_full_choice_set_bilingual(RbFullChoice *ch, const char *en, const char *ja) {
    if (!ch) return;
    if (en) strncpy(ch->description_en, en, sizeof(ch->description_en) - 1);
    if (ja) strncpy(ch->description_ja, ja, sizeof(ch->description_ja) - 1);
}

/* R4: exact 7-variant Rust Choice discriminant. Legacy `RbChoice.kind` has
   only 6 values and collapses SelectHeartType into SelectHeartColor and
   SelectLiveSuccess into SelectAutoAbility/SelectCard; `variant` preserves
   the 1:1 Rust shape, stamped from RbFullChoice.kind or rb_emit_choice. */
RbChoiceVariant rb_choice_variant(const RbChoice *ch) {
    if (!ch) return RB_CHOICE_VAR_SELECT_CARD;
    switch (ch->kind) {
    case RB_CHOICE_SELECT_CARD:
        if (ch->variant == RB_CHOICE_VAR_SELECT_LIVE_SUCCESS ||
            !strcmp(rb_cstr(ch->target), "select_live_success"))
            return RB_CHOICE_VAR_SELECT_LIVE_SUCCESS;
        return RB_CHOICE_VAR_SELECT_CARD;
    case RB_CHOICE_SELECT_POSITION:
        return RB_CHOICE_VAR_SELECT_POSITION;
    case RB_CHOICE_SELECT_HEART_COLOR:
        if (ch->variant == RB_CHOICE_VAR_SELECT_HEART_TYPE)
            return RB_CHOICE_VAR_SELECT_HEART_TYPE;
        return RB_CHOICE_VAR_SELECT_HEART_COLOR;
    case RB_CHOICE_SELECT_AUTO_ABILITY:
        if (ch->variant == RB_CHOICE_VAR_SELECT_LIVE_SUCCESS ||
            ch->auto_option_queue_index.n == 0)
            return RB_CHOICE_VAR_SELECT_LIVE_SUCCESS;
        return RB_CHOICE_VAR_SELECT_AUTO_ABILITY;
    case RB_CHOICE_SELECT_TARGET:
    default:
        return RB_CHOICE_VAR_SELECT_TARGET;
    }
}
const char *rb_choice_variant_name(RbChoiceVariant v) {
    switch (v) {
    case RB_CHOICE_VAR_SELECT_CARD:         return "SelectCard";
    case RB_CHOICE_VAR_SELECT_TARGET:       return "SelectTarget";
    case RB_CHOICE_VAR_SELECT_POSITION:     return "SelectPosition";
    case RB_CHOICE_VAR_SELECT_HEART_COLOR:  return "SelectHeartColor";
    case RB_CHOICE_VAR_SELECT_HEART_TYPE:   return "SelectHeartType";
    case RB_CHOICE_VAR_SELECT_AUTO_ABILITY: return "SelectAutoAbility";
    case RB_CHOICE_VAR_SELECT_LIVE_SUCCESS: return "SelectLiveSuccess";
    default:                                return "Unknown";
    }
}
void rb_choice_set_variant(RbChoice *ch, uint8_t variant) {
    if (!ch) return;
    ch->variant = (variant >= RB_CHOICE_VAR_SELECT_CARD &&
                   variant <= RB_CHOICE_VAR_SELECT_LIVE_SUCCESS) ? variant : 0;
}

/* TOMBSTONE (2026-12-29): rb_full_choice_to_header and rb_choice_result_is_skip
   had zero callers; live prompts go through rb_emit_choice directly. */

/* ── ChoiceRoute (types.rs:58-80) ───────────────────────────────────── */

const char *RB_PAY_SKIP_TARGET = "pay_optional_cost:skip_optional_cost";

/* TOMBSTONE (2026-12-29): parallel RbChoiceRouteKind enum + converters had zero callers. */




/* TOMBSTONE (2026-12-29): dead Rust-shape emulation layer deleted —
   Repeat prompt, TriggerEvent, EffectSpawnContext, ChoiceBuilder (21 methods),
   ArcStr serde, and LookAndSelectStep constructors all had zero callers.
   Live types.c surface is now 27 functions: value refs, zone snapshots,
   ability trace node, variant/choice-header conversion, and choice result. */
