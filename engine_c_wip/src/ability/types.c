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

/* Choice::set_description — replace the description field. */
void rb_choice_set_description(RbChoice *ch, const char *desc) {
    if (!ch || !desc) return;
    strncpy(ch->description, desc, sizeof(ch->description) - 1);
    ch->description[sizeof(ch->description) - 1] = '\0';
}

/* Choice::set_bilingual_descriptions — replace both prompt fields. */
void rb_choice_set_bilingual_descriptions(RbChoice *ch, const char *en, const char *ja) {
    if (!ch) return;
    if (en) {
        strncpy(ch->description, en, sizeof(ch->description) - 1);
        ch->description[sizeof(ch->description) - 1] = '\0';
        strncpy(ch->description_en, en, sizeof(ch->description_en) - 1);
        ch->description_en[sizeof(ch->description_en) - 1] = '\0';
    }
    if (ja) {
        strncpy(ch->description_ja, ja, sizeof(ch->description_ja) - 1);
        ch->description_ja[sizeof(ch->description_ja) - 1] = '\0';
    }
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
            !strcmp(ch->target, "select_live_success"))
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
            ch->n_auto_options == 0)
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
