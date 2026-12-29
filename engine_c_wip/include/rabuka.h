#ifndef RABUKA_H
#define RABUKA_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include "rb_features.h"
#include "rb_effect_extras.h"
#include "rb_condition_types.h"

/* ── Tag bytes (mirror engine/src/ability/vm.rs) ── */
#define RB_TAG_NULL      0x00
#define RB_TAG_FALSE     0x01
#define RB_TAG_TRUE      0x02
#define RB_TAG_I64       0x03
#define RB_TAG_F64       0x04
#define RB_TAG_STR       0x06
#define RB_TAG_ARRAY     0x07
#define RB_TAG_OBJECT    0x08
#define RB_TAG_OBJVAR    0x09

/* Rule 2.1 (ハートアイコン): 2.1.1.1 names the seven colours
   桃/赤/黄/緑/青/紫/橙; a player choosing a colour may pick any of those six
   but not 橙 (2.1.1.4); 2.1.1.2 is the colourless icon and 2.1.1.3 the wildcard
   treated as one of the six. The DRAW and SCORE icons are the special icons
   processed by 8.3.13.1 and 8.4.2.1. */
/* ── Heart colors (compile_cards.py HEART_COLORS) ── */
typedef enum {
    RB_HEART_PINK = 0, RB_HEART_RED, RB_HEART_YELLOW, RB_HEART_GREEN,
    RB_HEART_BLUE, RB_HEART_PURPLE, RB_HEART_ORANGE, RB_HEART_ALL,
    RB_HEART_DRAW, RB_HEART_SCORE, RB_HEART_ANY
} RbHeartColor;

typedef enum { RB_CT_SCHOOL = 0, RB_CT_LIVE, RB_CT_PROMISE } RbCardType;

/* ── Condition tree (decoded from bytecode; generic key/value node) ──
   Measured 2026-12-24 across all 1,143 abilities: max Condition fields = 14
   (24 gives >1.7x headroom vs old 64). CondValue is strictly tagged by `tag`,
   so the payload is a tagged union (12 B on 32-bit vs old 36-40 B). */
#define RB_MAX_COND_FIELD 24
#define RB_MAX_COND_ARR   32

typedef struct CondValue {
    uint8_t  tag;
    uint16_t arr_n;
    union {
        int64_t           i;
        int               b;
        char             *s;
        struct Condition *cond;    /* for nested condition */
        struct CondValue *arr;     /* for array of values */
    };
} CondValue;

typedef struct CondField {
    char    *key;
    CondValue v;
} CondField;

typedef struct Condition {
    uint8_t   variant;             /* OBJVAR discriminant (0..19) */
    uint8_t   n_fields;
    CondField fields[RB_MAX_COND_FIELD];
    /* R2 typed projection of fields[], generated from the same Rust schema
       that produces condition_decoder_gen.rs (rb_condition_types.h). Borrowed
       views into fields[] — no extra heap ownership, no release changes. */
    RbCondCommon typed;
    uint16_t     typed_slots[RB_COND_FIELD_COUNT]; /* field id -> fields[] index */
    uint8_t      typed_valid;
} Condition;

/* Project fields[] into the typed mirror; called automatically by rb_cond_eval
   so synthetic and decoded conditions both get typed fields. */
void rb_cond_project_typed(Condition *c);
/* O(1) typed field readers — no key strcmp in evaluator hot paths.
   ID is one of RbCondFieldId (rb_condition_types.h). */
const char *rb_cond_str(const Condition *c, int field_id);
int  rb_cond_int(const Condition *c, int field_id, int *out);
int  rb_cond_bool(const Condition *c, int field_id, int *out);
const struct Condition *rb_cond_obj(const Condition *c, int field_id);
RbCondVec rb_cond_vec(const Condition *c, int field_id);
/* Drop-in CondValue* view for legacy tag-based readers (no key strcmp). */
const CondValue *rb_cond_val(const Condition *c, int field_id);

/* Condition variant  Emirrors the discriminant order of the Rust
   `engine/src/core/card.rs:Condition` enum (Compound=0, Location=1, …).
   The bytecode serializer writes this exact index as the variant byte, so
   these enumerators are NOT arbitrary magic numbers: they are the same
   Rust enum tags, given names the way Rust's `match` would. Switch on the
   named constants instead of bare ints. */
typedef enum {
    RB_COND_COMPOUND = 0,   /* compound / or_condition */
    RB_COND_LOCATION,       /* card_count_condition / location_condition */
    RB_COND_COMPARISON,     /* comparison / both / all_cost / highest_cost_on_stage */
    RB_COND_MOVEMENT,       /* movement_condition / has_moved / not_moved */
    RB_COND_GROUP,          /* group_condition */
    RB_COND_APPEARANCE,     /* appearance_condition */
    RB_COND_TEMPORAL,       /* temporal_condition */
    RB_COND_STATE,          /* state / energy_state / state_change */
    RB_COND_RESOURCE,       /* resource_condition / card_blade_condition */
    RB_COND_ABILITY_FILTER, /* ability_filter_condition */
    RB_COND_SCORE_THRESHOLD,/* score_threshold_condition */
    RB_COND_CHOICE,         /* choice_condition / position_change_condition */
    RB_COND_COMPLEX,        /* complex_condition */
    RB_COND_POSITION,       /* position_condition */
    RB_COND_OPPONENT_CHOICE,/* opponent_choice_condition */
    RB_COND_OPPONENT_LIVE_SUCCESS, /* opponent_live_success */
    RB_COND_NO_EXCESS_HEART,/* no_excess_heart */
    RB_COND_ALWAYS_TRUE,    /* otherwise / action_success / custom */
    RB_COND_ANY_OF,         /* any_of_condition */
    RB_COND_ALL_REVEALED,   /* all_revealed_match_heart_color */
    /* Rust's 20th variant is StageMembersShareHeartColour
     * (condition_decoder_gen.rs:2093 -> build_stagemembersshareheartcolour),
     * NOT Unsupported. */
    RB_COND_STAGE_MEMBERS_SHARE, /* stage_members_share_heart_colour */
    /* Rust's 21st variant. `Condition::Unsupported` makes the condition FAIL -
     * it is not a neutral no-op (condition_decoder_gen.rs:2094). */
    RB_COND_UNSUPPORTED
} RbConditionVariant;

/* ── Ability effect tree (decoded from bytecode) ──
   Measured 2026-12-24 across all 1,143 abilities: max child = 4, max options = 3
   (16 gives 4x headroom vs old 64). Extras are typed fields generated in
   rb_effect_extras.h (RB_EX_KEY_COUNT descriptors); no fixed string-bag capacity
   remains. Scalar flags/counts are int16_t. */
#define RB_MAX_CHILD 16

/* Operator (core/card/condition.rs:267): discriminants match Rust 1:1. */
typedef enum {
    RB_OP_GE = 0,   /* ">=" */
    RB_OP_LTE,      /* "<=" */
    RB_OP_GT,       /* ">" */
    RB_OP_LT,       /* "<" */
    RB_OP_EQ        /* "=" (wire alias "==") */
} RbOperator;

/* ZoneId (core/types.rs:810): 32 variants in exact Rust discriminant order.
   Distinct from legacy RbZoneId (29 values, different order, no StageCenter/
   Left/Right) and RbAbilityZone; new typed fields use RbCoreZone only. */
typedef enum {
    RB_CORE_ZONE_STAGE = 0,
    RB_CORE_ZONE_STAGE_CENTER,
    RB_CORE_ZONE_STAGE_LEFT,
    RB_CORE_ZONE_STAGE_RIGHT,
    RB_CORE_ZONE_HAND,
    RB_CORE_ZONE_DECK,
    RB_CORE_ZONE_DECK_TOP,
    RB_CORE_ZONE_DECK_BOTTOM,
    RB_CORE_ZONE_DECK_TOP_OR_BOTTOM,
    RB_CORE_ZONE_DISCARD,
    RB_CORE_ZONE_WAITROOM,
    RB_CORE_ZONE_ENERGY,
    RB_CORE_ZONE_ENERGY_ZONE,
    RB_CORE_ZONE_ENERGY_DECK,
    RB_CORE_ZONE_SUCCESS_ZONE,
    RB_CORE_ZONE_LIVE_CARD_ZONE,
    RB_CORE_ZONE_SUCCESS_LIVE_ZONE,
    RB_CORE_ZONE_EMPTY_AREA,
    RB_CORE_ZONE_SAME_AREA,
    RB_CORE_ZONE_UNDER_MEMBER,
    RB_CORE_ZONE_LOOKED_AT,
    RB_CORE_ZONE_LOOKED_AT_REMAINING,
    RB_CORE_ZONE_REVEALED_CARDS,
    RB_CORE_ZONE_SELECTED_CARDS,
    RB_CORE_ZONE_THOSE_CARDS,
    RB_CORE_ZONE_PRECEDING_MOVED,
    RB_CORE_ZONE_RECENTLY_MOVED,
    RB_CORE_ZONE_FRONT,
    RB_CORE_ZONE_LIVE_TOTAL,
    RB_CORE_ZONE_RESOLUTION,
    RB_CORE_ZONE_EXCLUSION_ZONE,
    RB_CORE_ZONE_UNKNOWN,
    RB_CORE_ZONE_COUNT
} RbCoreZone;

/* R1c: typed string-list slice — indices into the ability string table
   (rb_get_string(idx)). Capacity 8 covers the measured corpus max 7
   (heart_colors); group_names/characters/card_names max 3. */
#define RB_STR_IDX_LIST_MAX 8
typedef struct RbStrIdxList {
    uint16_t idx[RB_STR_IDX_LIST_MAX];
    uint8_t  n;
} RbStrIdxList;

/* R1c: typed AbilityFilterBranch (effect.rs:385): ability_filter string-table
   index (-1 = None) + trigger string-list slice. Capacity 4 branches (corpus
   max 2). */
typedef struct RbAbBranch {
    int16_t      ability_filter_idx;
    RbStrIdxList triggers;
} RbAbBranch;

typedef struct AbilityEffect {
    char *text;
    char *target;
    Condition *condition;/* decoded condition tree (NULL if none) */
    struct AbilityEffect *child[RB_MAX_CHILD];
    struct AbilityEffect *options[RB_MAX_CHILD];
    /* R1g typed extras: one field per corpus/synthetic key (see
       rb_effect_extras.h); all static-key reads/writes go through the generated
       typed accessors. Only the dynamic wire-key decoder and debug reflection
       still use the string seam in alloc.c. */
    RbEffectExtras extras;
    /* compound sub-effects — mirror AbilityEffect::compound (ability/types.rs).
       These are decoded from their own wire keys (primary_effect / alternative_effect
       / followup_action / optional_action / conditional_action / result_condition /
       alternative_condition) instead of child[] so branch ordering is unambiguous and
       the generic pre-order walk in rb_execute_effect_ex never double-executes them. */
    struct AbilityEffect *primary_effect;
    struct AbilityEffect *alternative_effect;
    struct AbilityEffect *look_action;
    struct AbilityEffect *select_action;
    struct AbilityEffect *followup_action;
    struct AbilityEffect *optional_action;
    struct AbilityEffect *conditional_action;
    struct AbilityEffect *gained_effect;
    struct AbilityEffect *resource_on_select;
    struct AbilityEffect *opponent_action;
    Condition *result_condition;       /* a Condition, not an effect */
    Condition *alternative_condition;   /* a Condition, not an effect */
    /* activation_condition_parsed (ability/types.rs, mirrored by
       AbilityEffect::activation_condition_parsed_any). Checked on its own by
       AbilityResolver::can_activate_effect (resolver.rs:456-494) IN ADDITION TO
       `condition`: 13 abilities carry one, and on 9 of them it is the ONLY gate
       (`condition` is NULL). ADDITIVE field: no existing member's type or order
       changed. Owned by the effect; released in effect_free (vm.c). */
    Condition *activation_condition;
    int16_t count;        /* -1 = none */
    int16_t has_condition;
    int16_t is_optional;
    int16_t is_further;
    int16_t n_child;
    int16_t n_options;
    int16_t repeat_limit;                /* repeat_procedure: max ADDITIONAL iterations */
    int16_t conditional_flag;            /* effect.compound.conditional */
    int16_t conditional_negation;        /* effect.compound.conditional_negation (on_optional) */
    int16_t per_unit;                    /* per_unit count (0 = none) */
    int16_t per_unit_count;
    int16_t cost_reduction_per_group;    /* cost_reduction_per_group (0 = none) */
    int16_t distinct_flag;               /* per-unit distinct filter */
    char  id_field[32];                /* effect id (step output ref key) */
    char  self_target_field[8];        /* "true"/"false" */
    char  card_type_field[24];         /* member_card / live_card / energy_card */
    /* R1 typed decode (mirrors effect.rs action: ActionType and
       source/destination: Option<ZoneId>). R1h removed the legacy
       char *action / *source / *destination fields: the typed ordinals below
       are the ONLY storage. `*_valid == 1` means the canonical string derived
       via rb_action_type_to_str / rb_core_zone_to_str is exact (verified 1:1
       over all 2,665 decoded corpus effects); `*_valid == 0` means None.
       zone_id == -1 encodes None (absent/null); >= 0 is an RbCoreZone. */
    int16_t action_type;
    int16_t source_zone_id;
    int16_t dest_zone_id;
    uint8_t action_type_valid;
    uint8_t source_zone_valid;
    uint8_t dest_zone_valid;
    /* R1c typed filter list slices decoded straight from bytecode string-table
       indices (vm.c pre-pass). Replaces CSV flattening + space/quote splitting
       and JSON brace-slicing for the CardFilter lists. Capacities: measured
       corpus max 7 (heart_colors), 3 (group/characters/card_names), 2
       (cost_values, or_ability_filters); 8/4 give headroom. */
    RbStrIdxList filter_group_names;
    RbStrIdxList filter_exclude_group_names;
    RbStrIdxList filter_characters;
    RbStrIdxList filter_exclude_characters;
    RbStrIdxList filter_card_names;
    RbStrIdxList filter_ability_filter_triggers;
    RbStrIdxList filter_heart_colors;
    int16_t      filter_cost_values[8];
    uint8_t      n_filter_cost_values;
    RbAbBranch   filter_or_branches[4];
    uint8_t      n_filter_or_branches;
} AbilityEffect;

/* At most RB_KW_COUNT (10) distinct keyword enum values exist; 16 keeps a
   little headroom and fits the struct in 64 bytes. Was 64 (2026-12-23 RAM
   audit). */
#define RB_MAX_ABILITY_KEYWORDS 16

typedef struct Ability {
    char *full_text;
    char *triggerless_text;
    char *triggers;
    AbilityEffect *cost;    /* nullable */
    AbilityEffect *effect;  /* nullable */
    int16_t use_limit;      /* -1 = none, else 0..255 (Rust Option<u8>) */
    uint8_t is_null;
    uint8_t has_keywords;
    uint8_t n_keywords;
    unsigned char keywords[RB_MAX_ABILITY_KEYWORDS];
} Ability;

/* ── Portable allocator ── */
void *rb_malloc(size_t n);
void  rb_free(void *p);
char *rb_strdup2(const char *s);
/* Heap high-water meter (ENGINE_STRATEGY 8.3 item 4). The counters are only
   moved when the build defines RB_HEAP_METER; without it these read 0. The
   figure covers rb_malloc/rb_free traffic (the engine's own allocator), not
   direct libc malloc calls. */
size_t rb_heap_live_bytes(void);
size_t rb_heap_peak_bytes(void);
void   rb_heap_meter_reset(void);

/* ── Constants (engine/src/core/constants.rs) ── */
/* Rule 4.5.2: three member areas. */
#define RB_STAGE_SIZE          3
/* Rule 6.1.1.3: the energy deck is exactly 12 cards. */
#define RB_MAX_ENERGY_CARDS    12
/* Rule 8.2.2: up to 3 cards are set from hand in the live card set phase. */
#define RB_MAX_LIVE_CARDS      3
/* Rule 10.3.1 / 1.2.1.1: 3 cards in the success live zone wins. */
#define RB_VICTORY_CARD_COUNT  3
/* Shared bound for every card array (bags, choice candidate slots, reveal
   pools). MEASURED 2026-12-23 over the full gate + soak corpus with the
   [MEM_PEAK_ZONE] hook: largest bag 55 (deck starts at 60, hand/discard 55),
   energy 30, energy deck 15, live/success 3, under-cards 2; resume-yell and
   appearance-source 17. 128 is >2x the largest measured value. Was 512.
   Every array and its guard use this one constant, so they shrink together;
   a workload that needs more than this truncates at the guard rather than
   overflowing. An earlier attempt at 128 crashed parity_reveal_extra, but that
   was a STACK ESCAPE in look.c (sel_override parked into resume_eff), fixed
   2026-12-23 -- not a capacity requirement. Re-measure before lowering
   further. */
#ifndef RB_MAX_ZONE
#define RB_MAX_ZONE            128
#endif
#define RB_MAX_HAND            40
/* Rule 6.1.1.1: the main deck is exactly 48 member + 12 live = 60 cards. */
#define RB_MAX_DECK            60
#define RB_MAX_HEART_COLORS    11
#define RB_SCORE_WIN           7
#define RB_ENERGY_CAP          7
#define RB_MAX_CARD_IDS        4096
#define RB_EMPTY_SLOT          (-1)
#define RB_MAX_USED            256

static inline uint8_t rb_saturate_u8(int v) {
    if (v < 0) return 0;
    if (v > 255) return 255;
    return (uint8_t)v;
}
static inline int16_t rb_saturate_i16(int v) {
    if (v < -32768) return -32768;
    if (v > 32767) return 32767;
    return (int16_t)v;
}

/* Forward decl for condition eval (GameState defined below) */
struct GameState;
/* R2 explicit evaluation context (mirrors Rust ConditionContext<'a> in
   engine/src/ability/condition/mod.rs:59). Every condition evaluator takes
   this one context rather than guessing ambient GameState / host / phase
   scratch. `rb_cond_eval` is the canonical entry; the rb_eval_condition*
   functions remain thin wrappers until all call sites migrate. */
typedef struct RbCondCtx {
    const struct GameState *g;
    int actor;
    int host_cid;              /* -1 = no activating host card */
    int skip_phase_gate;       /* ConditionContext::skip_phase_gate */
    const int16_t *moved_cards;
    int moved_n;
    const int     *selected_cards;
    int selected_n;
    const char *const *selected_names;
    int selected_n_names;
} RbCondCtx;
int  rb_cond_eval(const RbCondCtx *ctx, const Condition *c);
int  rb_condition_equal(const Condition *a, const Condition *b);
/* ONE condition cache pair (resolver.rs:563-590), structural equality,
   retain + push. Used by both the activation gate and sequential loop. */
int  rb_cached_condition_verdict(const struct GameState *g, const Condition *cond, int *out);
void rb_store_condition_verdict(struct GameState *g, const Condition *cond, int passed);
int  rb_eval_condition(const struct GameState *g, int actor, const Condition *c);
int  rb_eval_condition_for_host(const struct GameState *g, int actor, int host_cid, const Condition *c);
int  rb_eval_condition_for_host_moved(const struct GameState *g, int actor, int host_cid,
                                      const Condition *c, const int16_t *moved_cards, int n_moved);
/* ONE shared moved-evidence reader for condition/effect-time "those_cards":
   ctx.moved_cards (explicit event batch / resolver selection.moved_cards),
   then the current entry's trigger_moved_cards snapshot, then the live
   recently_moved batch. Mirrors Rust ConditionContext / resolve_from_those_cards
   and replaces the deleted global g->those_cards relay. */
int  rb_cond_moved_batch(const RbCondCtx *ctx, int *out, int max);
int  rb_game_moved_batch(const struct GameState *g, int *out, int max);
/* comparison.rs:803-838 -- the most_hearts picker's recipient list (the
   superlative 「ほかのすべてのメンバーより多くのハートを持つメンバー」, used by
   PL!N-bp8-031-L Eutopia). Fills up to `max` card ids and returns the count;
   a tie for the maximum yields none. */
int  rb_condition_most_hearts(const struct GameState *g, int *out, int max);

/* ── Modifiers (engine/src/core/game_modifiers.rs) ── */
typedef struct { int16_t set; int16_t add; } RbModifierEntry;
static inline int rb_modifier_total(RbModifierEntry e) { return (int)e.set + (int)e.add; }

/* ── Sparse card-keyed modifier tables ──
   Rust's GameModifiers keys every modifier map by card id in a HashMap
   (game_modifiers.rs:271-288). The C port mirrors that with owned, dynamically
   grown open-addressed tables (no fixed capacity, no overflow drop).

   Encoding: slot.k1 = key + 1, with 0 meaning EMPTY. Every zeroed struct is a
   valid empty table (s == NULL, n == 0, cap == 0), so a fresh/zeroed RbMods is
   already initialized. Key is card_id for scalar maps and card_id*8 + color for
   per-color maps (valid keys 0..32766, so key+1 fits uint16_t).

   Storage: `s` is heap-owned by the table. Capacity is a power of two and
   doubles when n + 1 would exceed cap/2 (load factor <= 50%). Deletion uses
   backward-shift (no tombstones). Allocation failure aborts loudly
   ([ALLOC_FAIL]); there is no silent or capacity drop.

   OWNERSHIP: these tables are NOT trivially copyable values. rb_modmap_clear /
   rb_si16_clear reset entries in place while keeping the allocation for reuse;
   rb_modmap_free / rb_si16_free (and rb_mods_free / rb_game_destroy) release
   the heap array and zero the struct. A shallow struct copy would alias the
   slot array -- use the copy helpers if a value copy is ever needed. */
typedef struct { uint16_t k1; RbModifierEntry e; } RbModMapSlot;
typedef struct { RbModMapSlot *s; uint32_t n; uint32_t cap; } RbModMap;
typedef struct { uint16_t k1; int16_t val; } RbSi16Slot;
typedef struct { RbSi16Slot *s; uint32_t n; uint32_t cap; } RbSparseI16;

RbModifierEntry *rb_modmap_ref(RbModMap *m, int key);
const RbModifierEntry *rb_modmap_get(const RbModMap *m, int key);
void rb_modmap_clear_key(RbModMap *m, int key);
void rb_modmap_clear(RbModMap *m);
void rb_modmap_free(RbModMap *m);
/* Visits every live entry in slot order. The callback must not mutate the
   iterated map itself (mutating other maps / reading is fine). */
typedef void (*RbModMapVisitFn)(int key, const RbModifierEntry *e, void *ctx);
void rb_modmap_foreach(const RbModMap *m, RbModMapVisitFn fn, void *ctx);
int16_t rb_si16_get(const RbSparseI16 *m, int key, int16_t def);
void rb_si16_set(RbSparseI16 *m, int key, int16_t val, int16_t def);
void rb_si16_add(RbSparseI16 *m, int key, int delta, int16_t def);
void rb_si16_clear_key(RbSparseI16 *m, int key);
void rb_si16_clear(RbSparseI16 *m);
void rb_si16_free(RbSparseI16 *m);
typedef void (*RbSi16VisitFn)(int key, int16_t val, void *ctx);
/* Visits every live entry in slot order. Same no-mutate contract as
   rb_modmap_foreach. */
void rb_si16_foreach(const RbSparseI16 *m, RbSi16VisitFn fn, void *ctx);
static inline int rb_modkey2(int cid, int color) { return cid * 8 + color; }
static inline RbModifierEntry rb_modmap_val(const RbModMap *m, int key) {
    const RbModifierEntry *e = rb_modmap_get(m, key);
    RbModifierEntry z = {0, 0};
    return e ? *e : z;
}

/* Trace record — mirrors Rust AbilityApplication pushed by the *_with_trace
   modifier helpers (engine/src/core/game_modifiers.rs). Used for snapshot
   attribution; the portable core keeps a bounded ring (no consumer yet). */
/* Measured peak n_trace over the full gate + soak corpus (2026-12-23):
   14 entries. 32 keeps >2x headroom; the ring drops the oldest entry when
   full, matching Rust's compact_state behaviour. Was 64. */
#ifndef RB_MODS_TRACE_CAP
#define RB_MODS_TRACE_CAP 32
#endif
/* 128 on the host: parity_fw_effects FW-F3 asserts the trace label is
   effect.text EXACTLY, so a shorter cap truncates a real label and fails by
   design (96 was tried and rejected). A console profile may override it if it
   accepts truncated diagnostic labels. */
#ifndef RB_MODS_TRACE_TEXT
#define RB_MODS_TRACE_TEXT 128
#endif
typedef enum {
    RB_EFFECT_BLADE_BONUS = 0,
    RB_EFFECT_HEART_BONUS = 1,
    RB_EFFECT_SCORE_BONUS,
    RB_EFFECT_SCORE_SET,
    RB_EFFECT_TRANSFORM,
    RB_EFFECT_NEED_HEART_MOD,
    RB_EFFECT_HEART_OVERRIDE,
    RB_EFFECT_COST_BONUS,
    RB_EFFECT_COST_SET,
    RB_EFFECT_BLADE_SET,
    RB_EFFECT_BLADE_TYPE_SET
} RbEffectType;
typedef struct {
    int16_t source_card_id;
    int16_t target_card_id;
    int16_t amount;
    int8_t  effect_type;   /* RbEffectType */
    int8_t  heart_color;   /* -1 = none */
    /* Diagnostic attribution only: no engine logic reads this text (the
       live-scoring tally reads target_card_id / effect_type / amount).
       -DRB_MODS_TRACE_TEXT=0 compiles it out for a low-RAM profile: the
       entry drops from 136 B to 8 B and the whole ring from 4 352 B to
       256 B. The host keeps 128 because two parity tests pin the exact
       label and its UTF-8 truncation. */
#if RB_MODS_TRACE_TEXT > 0
    char    ability_text[RB_MODS_TRACE_TEXT];
#endif
} RbAbilityTraceEntry;

/* Q353 standing heart recolour (heart.rs:389-431, GameModifiers::
   heart_recolour_conversions): one entry per (member, destination colour) a
   transform_heart_colors resolved. `snap` is the member's constant heart
   bonus in that source colour at resolution time; the constant pass shifts
   only the INCREASE above it, so a growing constant source keeps converting
   while a one-shot gained heart keeps its colour (Q333). Colours are the C
   8-bucket heart indices -- the same space constant_heart stores. */
typedef struct { int16_t color; int16_t snap; int16_t shifted; } RbRecolourSrc;
typedef struct {
    int16_t card_id;
    int16_t dest;
    int n_src;
    int cap_src;
    RbRecolourSrc *src;
} RbHeartRecolour;

typedef struct {
    RbModMap        blade;        /* key = card id */
    RbModMap        heart;        /* key = card id * 8 + colour (0..7) */
    RbModMap        need_heart;   /* key = card id * 8 + colour (0..7) */
    RbModMap        score;        /* key = card id */
    RbModMap        cost;         /* key = card id */
    /* 2 bits per card: 0 none, 1 active, 2 wait. Values are bounded by the
       enum, and the only accesses are the accessors below, so 4096 B -> 1024 B
       (2026-12-23 RAM audit). */
    uint8_t         orientation[(RB_MAX_CARD_IDS + 3) / 4];
    /* 2 bits per card, remaining turns (clamped to 3). Every production caller
       passes turns=1 and the tick decrements, so 4096 B -> 1024 B (2026-12-23
       RAM audit). Access through the accessors below. */
    uint8_t         delayed_cannot_active[(RB_MAX_CARD_IDS + 3) / 4];
    /* constant-derived attribution (cleared on recalc) */
    RbSparseI16     constant_blade;  /* key = card id, default 0 */
    RbSparseI16     constant_score;
    RbSparseI16     constant_cost;
/* Success-zone bonus ledgers — Rust GameModifiers (game_modifiers.rs:244/247/250).
 * These are what makes E1 `evaluate_success_zone_constant_modifiers`
 * (modifiers.rs:2188) portable: its withdraw-then-reapply ledger needs to know
 * what it previously contributed, and without these it cannot.
 *
 * CORRECTION 2026-10-04 (field census). The previous text here read "They are
 * NOT cosmetic: Rust CLEARS and re-applies them on every live
 * (modifiers.rs:2194-2212), so in C a previous live's success-zone bonus can leak
 * into the next one." The leak warning is TRUE; the framing around it was false,
 * because it read as though the ledgers were live here. They are NOT: all three
 * are 0 writers / 0 readers in the C. Rust's live use is exact and local to ONE
 * function that has no C twin at all —
 * `evaluate_success_zone_constant_modifiers` takes each ledger with
 * `core::mem::take` (modifiers.rs:2200 / :2204 / :2211) and immediately withdraws
 * what it finds through `remove_blade_modifier` / `remove_heart_modifier` /
 * `remove_score_modifier` (:2201-2214). Outside that function the only other
 * mention of the three is a `log::debug!` inequality test (:2293-2302), so the
 * ledgers are load-bearing *for E1* and for nothing else.
 * Reachability: 214 constant effect nodes on member cards carry one of E1's four
 * actions. Mirrors `constant_cost` in shape. APPENDED, never inserted.
 * BLOCKED-ON: src/core/modifiers.c — port
 * `evaluate_success_zone_constant_modifiers` (Rust modifiers.rs:2188-2305) with
 * this take/withdraw/reapply prologue, and call it at the tail of
 * `rb_recalc_constants` (the modifiers.rs:1398 position). Until that lands these
 * three arrays stay 0W/0R and E1/E2 stay blocked, exactly as
 * PARITY_CHECKLIST.md items E1/E2 record. The header half of E1's blocker is
 * therefore ALREADY DONE — the stale text above used to ask for these lines. */
RbSparseI16     success_zone_blade_bonuses;   /* key = card id, default 0 */
RbSparseI16     success_zone_heart_bonuses;   /* key = card id*8+colour, default 0 */
RbSparseI16     success_zone_score_bonuses;
    RbSparseI16     constant_heart;      /* key = card id*8+colour, default 0 */
    RbSparseI16     constant_need_heart; /* key = card id*8+colour, default 0 */
    /* Per-player live TOTAL score bonus (Rust game_modifiers.rs
       p1/p2_constant_total_score_bonus). Constant scan with target="live_total"
       and runtime execute_modify_score live_total both feed these; consumed by
       live score (rb_live_calculate_score / allocate_and_verdict). */
    int16_t         p1_constant_total_score_bonus;
    int16_t         p2_constant_total_score_bonus;
    /* ver.1.09 / PL!-bp8-013-N: per-player 「成功ライブカード置き場にある
      ライブカードのスコアの合計を参照するとき…その合計の値を＋２する」 reference
       bonus (Rust game_modifiers.rs p1/p2_success_zone_score_ref_bonus, staged
      by modifiers.rs:1304-1316 and consumed by card_count.rs:1284-1302). NOT
       part of the live total: it only re-prices what other effects read. */
    int16_t         p1_success_zone_score_ref_bonus;
    int16_t         p2_success_zone_score_ref_bonus;
    RbSparseI16     heart_copy;           /* key = target card id, default -1 */
    RbSparseI16     heart_multiplier;     /* key = card id, default -1 */
    RbSparseI16     heart_multiplier_amt; /* key = card id, default 2 */
    RbSparseI16     blade_type;           /* key = card id, default -1 */
    RbSparseI16     heart_color_override; /* key = card id, default -1 */
    RbSparseI16     heart_override_count; /* key = card id, default 0 */
    int             last_cost_discard_count;       /* cards discarded as part of the last cost payment */
    int             last_cost_energy_count;        /* energy paid by the last cost payment (Rust
                                                      game_modifiers.rs:352 last_cost_energy_count,
                                                      accumulated by add_last_cost_energy :907-910 and
                                                      cleared by clear_last_cost_tracking :912-917) */
    int             last_cost_moved_card_ids[8]; /* ids moved for the last cost (mirrors Rust mods.last_cost_moved_card_ids) */
    int             n_last_cost_moved_card_ids;
    /* last_under_move_host_ids — mirrors game_modifiers.rs last_under_move_host_ids
        (SmallVec<[i16;4]>). Stage member ids that hosted the cards pulled by the
        most recent move_from_under_member, so a following 「そうした場合、そのメンバーは…」
        gain step can target them specifically (resolve_gain_resource_targets). */
    int16_t         last_under_move_host_ids[4];
    int             n_last_under_move_host_ids;
    /* snapshot-trace ring (mirrors AbilityApplication buffer of *_with_trace) */
    RbAbilityTraceEntry trace[RB_MODS_TRACE_CAP];
    int             n_trace;
    /* Rust game_modifiers.rs:227: SmallVec<[u64;4]>. Keys fold in
     * movement_event_counter so they are PER-MOVE, not per-card; pushed at
     * abilities.rs:1159-1162, cleared at modifiers.rs:2018. C's
     * batch_triggered_keys is a different, weaker scope. */
    uint64_t opp_cause_fired_keys[16];
    int n_opp_cause_fired_keys;
    /* mods.orange_blade_grant[seat] (game_modifiers.rs) — set by
     * grant_blade_heart (effects/blade.rs:167), cleared by the
     * "grant_blade_heart" expiry arm of revert_expired_effect. Qualifies
     * yell-revealed members lazily at read sites; expiry owns the revert. */
    uint8_t         orange_blade_grant[2];
    /* mods.last_recolour_changed_count / last_recolour_target_card
     * (game_modifiers.rs) — written by transform_heart_colors
     * (effects/heart.rs:379-380); read by the 「これにより5つ以上…」
     * follow-up condition. Target is -1 until a recolour moves a heart. */
    int             last_recolour_changed_count;
    int             last_recolour_target_card;
    /* Q353 standing recolour conversions (see RbHeartRecolour above):
       registered by transform_heart_colors, shifted by rb_recalc_constants.
       Owned dynamic vector (Rust Vec, unbounded); freed in rb_mods_free and
       deep-copied by rb_mods_copy. */
    RbHeartRecolour *recolour;
    int16_t         n_recolour;
    int16_t         cap_recolour;

} RbMods;

/* The ONLY way to read/write RbMods.orientation (2 bits per card).
   Out-of-range ids read as 0 and writes are ignored, matching the old dense
   array's guarded accessors. */
static inline int rb_mods_orientation_get(const RbMods *m, int cid) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return (m->orientation[cid >> 2] >> ((cid & 3) * 2)) & 3;
}
static inline void rb_mods_orientation_set(RbMods *m, int cid, int v) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    unsigned sh = (unsigned)(cid & 3) * 2;
    uint8_t *b = &m->orientation[cid >> 2];
    *b = (uint8_t)((*b & ~(3u << sh)) | ((unsigned)(v & 3) << sh));
}
/* RbMods.delayed_cannot_active, 2 bits per card (remaining turns, max 3). */
static inline int rb_mods_delayed_get(const RbMods *m, int cid) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return (m->delayed_cannot_active[cid >> 2] >> ((cid & 3) * 2)) & 3;
}
static inline void rb_mods_delayed_set(RbMods *m, int cid, int v) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    unsigned sh = (unsigned)(cid & 3) * 2;
    uint8_t *b = &m->delayed_cannot_active[cid >> 2];
    *b = (uint8_t)((*b & ~(3u << sh)) | ((unsigned)(v & 3) << sh));
}

void rb_mods_init(RbMods *m);
RbHeartRecolour *rb_mods_add_recolour(RbMods *m, int card_id, int dest);
int rb_mods_recolour_add_src(RbHeartRecolour *conv, int color, int snap);
void rb_mods_remove_recolour(RbMods *m, int index);
void rb_mods_clear_recolour(RbMods *m);
void rb_mods_free(RbMods *m);
/* Deep copy into a fresh/freed destination. */
void rb_modmap_copy(RbModMap *dst, const RbModMap *src);
void rb_si16_copy(RbSparseI16 *dst, const RbSparseI16 *src);
void rb_mods_copy(RbMods *dst, const RbMods *src);
void rb_mods_clear_card(RbMods *m, int card_id);
int  rb_mods_get_blade(RbMods *m, int card_id);
void rb_mods_add_blade(RbMods *m, int card_id, int delta);
void rb_mods_set_blade(RbMods *m, int card_id, int value);
int  rb_mods_get_heart(RbMods *m, int card_id, int color);
void rb_mods_add_heart(RbMods *m, int card_id, int color, int delta);
int  rb_mods_get_need_heart(RbMods *m, int card_id, int color);
void rb_mods_add_need_heart(RbMods *m, int card_id, int color, int delta);
void rb_mods_set_need_heart(RbMods *m, int card_id, int color, int value);
int  rb_mods_get_score(RbMods *m, int card_id);
void rb_mods_add_score(RbMods *m, int card_id, int delta);
void rb_mods_set_score(RbMods *m, int card_id, int value);
int  rb_mods_get_cost(RbMods *m, int card_id);
int  rb_baton_grant_adjustment(struct GameState *g, int source_id, int arriver_id);
void rb_mods_add_cost(RbMods *m, int card_id, int delta);
void rb_mods_set_cost(RbMods *m, int card_id, int value);
const char *rb_mods_get_orientation(RbMods *m, int card_id);
void rb_mods_set_orientation(RbMods *m, int card_id, const char *s);
int  rb_mods_is_delayed_cannot_active(RbMods *m, int card_id);
void rb_mods_add_delayed_cannot_active(RbMods *m, int card_id, uint8_t turns);
void rb_mods_tick_delayed_for(RbMods *m, const int *owned, int n_owned);
/* set-override accessors (mirror get_*_set_modifier / get_cost_modifier_set) */
int  rb_mods_get_blade_set(RbMods *m, int card_id);
void rb_mods_clear_blade_set(RbMods *m, int card_id);
int  rb_mods_get_score_set(RbMods *m, int card_id);
void rb_mods_clear_score_set(RbMods *m, int card_id);
int  rb_mods_get_cost_set(RbMods *m, int card_id);
void rb_mods_clear_cost_set(RbMods *m, int card_id);
/* remove a previously-added delta (mirror remove_*_modifier) */
void rb_mods_remove_blade(RbMods *m, int card_id, int delta);
void rb_mods_remove_heart(RbMods *m, int card_id, int color, int delta);
/* rb_mods_remove_need_heart was DELETED 2026-10-03. Rust has NO
 * remove_need_heart_modifier anywhere in engine/src (0 hits); the faithful form
 * is rb_mods_add_need_heart(cid, color, -delta) per game_state/modifiers.rs:615-619.
 * Do NOT re-add this declaration - there is no definition. */
void rb_mods_remove_score(RbMods *m, int card_id, int delta);
void rb_mods_remove_cost(RbMods *m, int card_id, int delta);
/* heart_override / heart_copy / blade_type / heart_color_multiplier
   (mirror GameModifiers set/get/clear accessors for those fields) */
void rb_mods_set_heart_override(RbMods *m, int card_id, int color, int count);
void rb_mods_remove_heart_override(RbMods *m, int card_id);
int  rb_mods_get_heart_override(RbMods *m, int card_id, int *out_count);
void rb_mods_set_heart_copy(RbMods *m, int target_card_id, int source_card_id);
int  rb_mods_get_heart_copy(RbMods *m, int target_card_id);
void rb_mods_set_blade_type(RbMods *m, int card_id, int color);
void rb_mods_clear_blade_type(RbMods *m, int card_id);
int  rb_mods_get_blade_type(RbMods *m, int card_id);
void rb_mods_set_heart_color_multiplier(RbMods *m, int card_id, int color);
int  rb_mods_get_heart_color_multiplier(RbMods *m, int card_id);
/* *_with_trace — mirror add_*_modifier_with_trace (push an AbilityApplication
   onto the bounded snapshot-trace ring in addition to applying the modifier). */
void rb_mods_add_blade_with_trace(RbMods *m, int card_id, int delta,
                                  int source_card_id, const char *ability_text);
void rb_mods_add_heart_with_trace(RbMods *m, int card_id, int color, int delta,
                                  int source_card_id, const char *ability_text);
int  rb_mods_trace_len(const RbMods *m);
void rb_mods_trace_push(RbMods *m, int source_card_id, const char *ability_text,
                        int effect_type, int target_card_id, int heart_color, int amount);

typedef struct { uint8_t slot; int32_t delta; } RbYellMod;

/* ── Card (decoded from cards.bin) ── */
#ifndef RB_MAX_HEARTS
#define RB_MAX_HEARTS 64
#endif
typedef struct {
    uint16_t card_no_idx, name_idx, series_idx, group_idx;
    uint16_t unit_idx, img_idx, product_idx, rare_idx, ability_idx;
    uint8_t  type_flags;
    uint8_t  cost, blade, score, num_base, num_blade, num_need;
    /* Presence bits from the record. Rust Card holds cost/score as
       Option<u8>; the C stores them as plain values, so without these a
       card with NO cost is indistinguishable from one whose cost is 0
       (rb_card_matches_cost_limit branches on c.cost.or(c.score)). */
    uint8_t  has_cost, has_score;
    int      has_special;
    uint8_t  special_color, special_count;
    uint8_t  heart_color[RB_MAX_HEARTS];
    uint8_t  heart_count[RB_MAX_HEARTS];
    int      n_hearts;
    char    *name;
    Ability *ability;   /* nullable, owned */
} Card;

/* ── Lifecycle ── */
int  rb_load(const char *data_dir);   /* load cards.bin + abilities_strings.bin */
int  rb_load_mem(const unsigned char *cards_blob, long cards_len,
                 const unsigned char *abstr_blob, long abstr_len); /* load from in-memory blobs (CD/romdisk/etc.) */
int  rb_load_streaming(const char *dir,
                       unsigned char *(*read_fn)(const char *path, long *out_len)); /* alt I/O */
int  rb_load_gen_data(const unsigned char *buf, long len); /* populate offset tables from storage */
#ifdef CDI_DISC_DATA
/* CD-i ~1.5 MB target: stream cards.bin + abilities_strings.bin from /cd via
   POSIX open/lseek/read with an on-demand string cache; bytecode and gen_data
   offset tables come from embedded blobs. */
int  rb_load_cdi(const char *data_dir);
#endif
#ifdef RB_ROM_STRINGS
/* ROM-embedded build: cards.bin / abilities_strings.bin live in ROM; the
   caller passes their addresses and rb_load_rom() builds pointer tables that
   index directly into the blobs (no per-string copy). */
int  rb_load_rom(const unsigned char *cards_blob, long cards_len,
                 const unsigned char *abstr_blob, long abstr_len);
#endif
void rb_unload(void);
uint32_t rb_num_cards(void);
uint32_t rb_num_abilities(void);
uint32_t rb_card_resolve_template_id(uint32_t i);

/* Compact 1-byte per-ability property bitmask (lazy-populated on first decode,
   ~985 B total) used to skip irrelevant bytecode decodes in hot scans. */
enum {
    RB_ABFLAG_KNOWN        = 1u << 0,
    RB_ABFLAG_CONSTANT     = 1u << 1, /* has 常時 trigger */
    RB_ABFLAG_MOD_COST     = 1u << 2, /* effect tree contains modify_cost / set_cost */
    RB_ABFLAG_FROM_DISCARD = 1u << 3, /* activation_condition.location == discard/waitroom */
    RB_ABFLAG_DOUBLE_BATON = 1u << 4, /* play_baton_touch with count > 1 */
    RB_ABFLAG_CAN_ACTIVATE = 1u << 5, /* MAIN / ACTIVATION / (AUTO+cost) / BATON_TOUCH */
    RB_ABFLAG_RESTRICTION  = 1u << 6, /* effect tree contains restriction */
    RB_ABFLAG_AUTO         = 1u << 7  /* matches 自動 trigger */
};
uint8_t rb_ability_flags(uint32_t ability_idx);
uint8_t rb_card_ability_flags(uint32_t card_idx, int n);

/* Parity dump support (docs/PARITY_HARNESS_DESIGN.md §7): with this on, game
   setup keeps the caller's deck order instead of shuffling, so a Rust and a C
   dump can start from the same deal even though the engines do not share an
   RNG. Default off -- production always shuffles. */
void rb_set_deterministic_deck_order(int on);
int  rb_deterministic_deck_order(void);

/* ── String table (abilities) ── */
const char *rb_get_string(uint32_t idx);
const char *get_string(uint32_t idx);
const unsigned char *bytecode_slice(uint8_t ci, uint32_t start, uint32_t len);

typedef struct { uint8_t chunk; uint16_t start; uint16_t len; } AbilityLoc;
extern const AbilityLoc ABILITY_LOCS[];

extern const uint32_t NUM_ABILITIES;
extern const uint16_t *OFFSET_DELTAS;
extern const uint32_t *STRINGS_OFFSETS;
extern const uint16_t *CARD_ABILITY_PAIRS;
extern const unsigned char *BYTECODE;
extern const uint32_t BYTECODE_LEN;
extern const uint32_t DECOMPRESSED_LEN;

/* ── Decode-fallback audit (mirrors vm.rs DECODE_FALLBACKS) ── */
#define RB_DECODE_AUDIT_MAX 4096
void rb_note_decode_fallback(int ability, const char *field, const char *value);
uint32_t rb_decode_fallback_count(void);
int rb_decode_fallback_abilities(uint32_t *out, int max);

/* ── Decode ── */
int  rb_decode_ability(uint32_t idx, Ability *out);     /* returns 1 on success */
int  rb_get_ability(uint32_t idx, Ability *out);         /* returns 1 even for empty/default */
int  rb_count_empty_bytecode_abilities(void);            /* audit: empty slices */
void rb_free_ability(Ability *a);
void rb_effect_free(AbilityEffect *e);
AbilityEffect *rb_effect_deep_clone(const AbilityEffect *e);
void rb_free_condition(Condition *c);

/* ── AbilityEffect extras seam (R1f/R1g) ───────────────────────────────────
   The ONLY readers/writers of AbilityEffect.extras (typed RbEffectExtras,
   rb_effect_extras.h). R1f collapsed 27 duplicated static *_extra scanners and
   ~50 inline loops onto this API; R1g replaced the string bag behind it with
   typed fields selected by a generated key->offset descriptor table, so no
   call site changed. STR values are heap copies (rb_strdup2/rb_free); BOOL and
   INT values are int32_t with a `has` bit, formatted back on read. */
int  rb_effect_set_extra(AbilityEffect *e, const char *key, const char *val);
void rb_effect_free_extras(AbilityEffect *e);
int  rb_effect_clone_extras(const AbilityEffect *src, AbilityEffect *dst);
int  rb_effect_extra_count(const AbilityEffect *e);
const char *rb_effect_extra_key_at(const AbilityEffect *e, int i);
const char *rb_effect_extra_value_at(const AbilityEffect *e, int i);
/* Shallow-stack-clone primitives (resolver.c cost fold, pca fold, triggers.c
   inherited wrapper, move.c filter view, literal `view` structs): a stack copy
   whose extras BORROW the original effect's strings and is never freed. */
int  rb_effect_append_extra_borrowed(AbilityEffect *e, const char *key, const char *val);
void rb_effect_release_extra_slot(AbilityEffect *e, int slot);
void rb_effect_clear_extras_shallow(AbilityEffect *e);

/* ── Trigger system (mirrors engine/src/triggers.rs) ── */
/* Rule 9.1.1 splits abilities into 起動能力 (ACTIVATION, 9.1.1.1), 自動能力
   (AUTO, 9.1.1.2) and 常時能力 (CONSTANT, 9.1.1.3); DEBUT / LIVE_START /
   LIVE_SUCCESS are the keyword triggers of 11.5 / 11.6 / 11.7, MAIN is the main
   phase (7.7) and BATON_TOUCH the バトンタッチ event (9.6.2.3.3.1). */
typedef enum {
    RB_TK_ACTIVATION = 0, RB_TK_AUTO, RB_TK_CONSTANT, RB_TK_DEBUT,
    RB_TK_LIVE_START, RB_TK_LIVE_SUCCESS, RB_TK_MAIN, RB_TK_BATON_TOUCH, RB_TK_COUNT
} RbTriggerKind;

/* Rule 11: 登場 (11.5), ライブ開始時 (11.6) and ライブ成功時 (11.7) are the
   keyword triggers; 起動 / 自動 / 常時 are the ability kinds of 9.1.1 and メイン
   the main phase (7.7). */
/* Trigger string constants (engine/src/triggers.rs) */
#define RB_TSTR_ACTIVATION    "起動"
#define RB_TSTR_AUTO          "自動"
#define RB_TSTR_CONSTANT      "常時"
#define RB_TSTR_DEBUT         "登場"
#define RB_TSTR_LIVE_START    "ライブ開始時"
#define RB_TSTR_LIVE_SUCCESS  "ライブ成功時"
#define RB_TSTR_MAIN          "メイン"
#define RB_TSTR_BATON_TOUCH   "baton touch"
#define RB_TSTR_DEBUT_EN      "Debut"
#define RB_TSTR_LIVE_SUCCESS_EN "live_success"

RbTriggerKind rb_trigger_from_token(const char *s);
int rb_parse_triggers(const char *triggers, RbTriggerKind *out, int max);
const char *rb_canonical_trigger(const char *raw);
const char *rb_trigger_zone_id(int is_stage);
const char *rb_trigger_zone_label(int is_stage);
/* rb_trigger_to_texticon WAS HERE and was DELETED 2026-10-05, together with
 * its definition in src/turn/triggers.c. Its only caller engine-wide is
 * Rust game/display.rs:1569 and :1599 (the `bonus_triggers` badge map), and
 * the C has no display layer, so it had zero reachable callers here. The
 * tombstone and the full deleted body are at src/turn/triggers.c, which is
 * where the Rust citation (triggers.rs:139-149) is recorded. */
int rb_ability_has_trigger(const Ability *a, RbTriggerKind kind);
const char *rb_ability_triggerless_text(const Ability *a);
const char *rb_card_short_label(int card_id);
/* Rule 11 (キーワードとキーワード能力): TURN1 11.2, TURN2 11.3, DEBUT 11.5,
   LIVE_START 11.6, LIVE_SUCCESS 11.7, CENTER 11.8, LEFT_SIDE 11.9, RIGHT_SIDE
   11.10, POSITION_CHANGE 11.11, FORMATION_CHANGE 11.12. */
typedef enum {
    RB_KW_TURN1 = 0, RB_KW_TURN2, RB_KW_DEBUT, RB_KW_LIVE_START,
    RB_KW_LIVE_SUCCESS, RB_KW_CENTER, RB_KW_LEFT_SIDE, RB_KW_RIGHT_SIDE,
    RB_KW_POSITION_CHANGE, RB_KW_FORMATION_CHANGE, RB_KW_COUNT
} RbKeyword;
RbKeyword rb_keyword_from_str(const char *s);
int rb_decode_keywords(const unsigned char *arr, uint32_t arr_len, RbKeyword *out, int max);
int rb_decode_card_by_index(uint32_t i, Card *out);    /* 0..num_cards-1 */
void rb_free_card(Card *c);
int rb_card_get_card_by_id(int card_id, Card *out);
int rb_card_get_card_by_no(const char *card_no, Card *out);
int rb_card_get_card(const char *card_no);
int rb_card_get_card_names(int card_id, char *out, size_t out_sz);
int rb_card_database_create_copy(int template_id);
uint16_t rb_card_ability_idx(uint32_t i);   /* 0xFFFF if none  Efirst ability only (legacy) */
const unsigned char *rb_card_record(uint32_t i);
uint32_t rb_card_record_len(uint32_t i);
int rb_card_cost_by_id(uint32_t i);
const unsigned char *rb_bc_slice(uint32_t idx, uint32_t *out_len);
const char *rb_card_string(uint16_t idx);
int rb_find_card_by_no(const char *card_no); /* linear scan cards.bin card_no strings, -1 if not found */
int rb_card_get_card_id(const char *card_no);
int rb_register_card_copy(int copy_id, int template_id);
int rb_create_card_copy(int template_id);
void rb_card_copy_pool_reset(void);
/* Multi-ability support  Ecards can have 1..N abilities (e.g. hanayo debut+constant).
   The pairs table RBKA_CARD_ABILITY_PAIRS maps card_no string idx ↁEability idx.
   Use these to iterate all abilities for a card (mirrors Rust Card.abilities:Vec). */
extern const uint16_t RBKA_CARD_ABILITY_PAIRS[];
int rb_card_num_abilities(uint32_t card_idx); /* count of abilities for card */
int rb_card_get_ability_idx(uint32_t card_idx, int n, uint32_t *out_ability_idx); /* nth ability idx */
int rb_decode_card_ability(uint32_t card_idx, int n, Ability *out); /* decode nth ability */

/* ════════════════════════════════════════════════════════════════════
    Engine  Egame state + turn loop + faithful effect execution.
    The decoder (above) is byte-identical to the Rust VM. The execution
    below is a real, working port of the core rules (constants.rs /
    phases.rs / actions.rs): zones, a 3-position stage, energy, the
    Live/performance heart loop, and a broad action-verb dispatch.
    Host I/O (fopen) lives only in data.c:rb_load; bare-metal ports
    provide rb_load_streaming with a custom read_fn and compile with
    -DRB_NO_MALLOC (bump arena in src/alloc.c).
    ════════════════════════════════════════════════════════════════════ */

/* Rule 4 (領域): HAND is 4.11 手札, DECK 4.8 メインデッキ置き場, STAGE the
   ステージ of 4.4 with its メンバーエリア (4.5), DISCARD 4.12 控え室 (waitroom),
   ENERGY 4.7 エネルギー置き場, LIVE 4.6 ライブカード置き場, SUCCESS 4.10
   成功ライブカード置き場 and RESOLUTION 4.14 解決領域. The energy deck (4.9) is
   RbPlayer.energy_deck, not one of these values. */
typedef enum {
    RB_ZONE_HAND = 0,
    RB_ZONE_DECK,
    RB_ZONE_STAGE,
    RB_ZONE_DISCARD,    /* waitroom */
    RB_ZONE_ENERGY,
    RB_ZONE_LIVE,       /* live card zone */
    RB_ZONE_SUCCESS,    /* success live card zone */
    RB_ZONE_RESOLUTION
} RbZone;

/* Compact zone identifier (mirrors engine/src/core/types.rs::ZoneId).
     Replaces free-form zone strings in movement/position events so the engine
     can compare, alias, and serialize zones without heap-allocated strings.
     The wire names match the Rust as_str() mapping (stage/hand/deck/...). */
/* Rule 4: the physical areas these ids name are 4.4 ステージ (STAGE), 4.11
   手札 (HAND), 4.8 メインデッキ置き場 (DECK, with DECK_TOP / DECK_BOTTOM as
   positions in it -- 4.8.2 keeps its order), 4.12 控え室 (DISCARD / WAITROOM),
   4.7 エネルギー置き場 (ENERGY), 4.9 エネルギーデッキ置き場 (ENERGY_DECK),
   4.10 成功ライブカード置き場 (SUCCESS_ZONE / SUCCESS_LIVE_ZONE), 4.6
   ライブカード置き場 (LIVE_CARD_ZONE), 4.13 除外領域 (EXCLUSION_ZONE) and 4.14
   解決領域 (RESOLUTION); UNDER_MEMBER is the stacking of 4.5.5 and FRONT the
   正面のエリア of 4.5.7. The rest are engine-internal pseudo-zones (looked at
   / revealed / selected / those cards / ...) with no rule counterpart. */
typedef enum {
    RB_ZONEID_STAGE = 0,
    RB_ZONEID_HAND,
    RB_ZONEID_DECK,
    RB_ZONEID_DECK_TOP,
    RB_ZONEID_DECK_BOTTOM,
    RB_ZONEID_DISCARD,
    RB_ZONEID_WAITROOM,
    RB_ZONEID_ENERGY,
    RB_ZONEID_ENERGY_ZONE,
    RB_ZONEID_ENERGY_DECK,
    RB_ZONEID_SUCCESS_ZONE,
    RB_ZONEID_LIVE_CARD_ZONE,
    RB_ZONEID_SUCCESS_LIVE_ZONE,
    RB_ZONEID_EMPTY_AREA,
    RB_ZONEID_SAME_AREA,
    RB_ZONEID_UNDER_MEMBER,
    RB_ZONEID_LOOKED_AT,
    RB_ZONEID_REVEALED_CARDS,
    RB_ZONEID_SELECTED_CARDS,
    RB_ZONEID_RESOLUTION,
    RB_ZONEID_EXCLUSION_ZONE,
    RB_ZONEID_DECK_TOP_OR_BOTTOM,
    RB_ZONEID_LOOKED_AT_REMAINING,
    RB_ZONEID_THOSE_CARDS,
    RB_ZONEID_PRECEDING_MOVED,
    RB_ZONEID_RECENTLY_MOVED,
    RB_ZONEID_FRONT,
    RB_ZONEID_LIVE_TOTAL,
    RB_ZONEID_UNKNOWN
} RbZoneId;

/* Ability zone identifier (mirrors engine/src/core/ability/enums.rs::Zone).
   Used only for the from_ability_zone / to_ability_zone conversion functions.
   Discriminant order matches the Rust enum exactly. */
/* Rule 4.5.2.1: the STAGE_CENTER/LEFT/RIGHT values are the three member areas
   左サイドエリア / センターエリア / 右サイドエリア; the rest are the same zone
   names listed above RbZoneId (section 4 areas plus engine pseudo-zones). */
typedef enum {
    RB_ABILITY_ZONE_HAND = 0,
    RB_ABILITY_ZONE_STAGE,
    RB_ABILITY_ZONE_STAGE_CENTER,
    RB_ABILITY_ZONE_STAGE_LEFT,
    RB_ABILITY_ZONE_STAGE_RIGHT,
    RB_ABILITY_ZONE_DISCARD,
    RB_ABILITY_ZONE_WAITROOM,
    RB_ABILITY_ZONE_ENERGY,
    RB_ABILITY_ZONE_ENERGY_ZONE,
    RB_ABILITY_ZONE_DECK,
    RB_ABILITY_ZONE_DECK_TOP,
    RB_ABILITY_ZONE_DECK_BOTTOM,
    RB_ABILITY_ZONE_SUCCESS_ZONE,
    RB_ABILITY_ZONE_LIVE_CARD_ZONE,
    RB_ABILITY_ZONE_SUCCESS_LIVE_ZONE,
    RB_ABILITY_ZONE_ENERGY_DECK,
    RB_ABILITY_ZONE_EMPTY_AREA,
    RB_ABILITY_ZONE_SAME_AREA,
    RB_ABILITY_ZONE_UNDER_MEMBER,
    RB_ABILITY_ZONE_LOOKED_AT,
    RB_ABILITY_ZONE_REVEALED_CARDS,
    RB_ABILITY_ZONE_SELECTED_CARDS,
    RB_ABILITY_ZONE_RESOLUTION,
    RB_ABILITY_ZONE_EXCLUSION_ZONE,
    RB_ABILITY_ZONE_PRECEDING_MOVED,
    RB_ABILITY_ZONE_RECENTLY_MOVED,
    RB_ABILITY_ZONE_THOSE_CARDS,
    RB_ABILITY_ZONE_LOOKED_AT_REMAINING,
    RB_ABILITY_ZONE_DECK_TOP_OR_BOTTOM,
    RB_ABILITY_ZONE_FRONT,
    RB_ABILITY_ZONE_UNKNOWN,
    RB_ABILITY_ZONE_LIVE_TOTAL
} RbAbilityZone;

/* ── ability/enums.rs: typed ability enums ── */
typedef enum {
    RB_TARGET_SELF = 0,
    RB_TARGET_OPPONENT,
    RB_TARGET_BOTH,
    RB_TARGET_EITHER
} RbTargetPlayer;

typedef enum {
    RB_PLACEMENT_FILTER_SELF_AS_SOURCE = 0,
    RB_PLACEMENT_UNDER_THIS_MEMBER,
    RB_PLACEMENT_UNDER_CHOSEN_MEMBER
} RbPlacementTarget;

/* Rule 5 (特定行動) is the rule vocabulary behind several of these verbs: 5.2
   アクティブにする/ウェイトにする (CHANGE_STATE), 5.4 置く (MOVE_CARDS), 5.5
   シャッフルする (SHUFFLE), 5.6.1 1枚引く (DRAW_CARD), 5.7 上から見る (LOOK_AT),
   5.9 を支払う (PAY_ENERGY), 5.10 エネルギーをメンバーの下に置く
   (PLACE_ENERGY_UNDER_MEMBER); POSITION_CHANGE is 11.11 ポジションチェンジ.
   The rest are engine verbs with no single rule entry. */
typedef enum {
    RB_ACTION_DRAW_CARD = 0,
    RB_ACTION_DRAW_UNTIL_COUNT,
    RB_ACTION_MOVE_CARDS,
    RB_ACTION_DISCARD_CARD,
    RB_ACTION_SELECT,
    RB_ACTION_SELECT_NUMBER,
    RB_ACTION_SELECT_CARDS,
    RB_ACTION_LOOK_AND_SELECT,
    RB_ACTION_LOOK_AT,
    RB_ACTION_REVEAL,
    RB_ACTION_REVEAL_PER_GROUP,
    RB_ACTION_REVEAL_UNTIL_LIVE_CARD,
    RB_ACTION_REVEAL_UNTIL_CHOSEN_CARD,
    RB_ACTION_CHANGE_STATE,
    RB_ACTION_POSITION_CHANGE,
    RB_ACTION_ROTATION,
    RB_ACTION_PLACE_ENERGY_UNDER_MEMBER,
    RB_ACTION_MODIFY_REQUIRED_HEARTS_SUCCESS,
    RB_ACTION_GAIN_RESOURCE,
    RB_ACTION_PAY_ENERGY,
    RB_ACTION_GAIN_ABILITY,
    RB_ACTION_GAIN_ABILITY_FROM_SOURCE,
    RB_ACTION_INVALIDATE_ABILITY,
    RB_ACTION_SUPPRESS_ABILITY_TRIGGER,
    RB_ACTION_ACTIVATE_ABILITY,
    RB_ACTION_MODIFY_COST,
    RB_ACTION_MODIFY_YELL_SOURCE,
    RB_ACTION_SET_COST,
    RB_ACTION_SET_CARD_IDENTITY,
    RB_ACTION_SET_COST_TO_USE,
    RB_ACTION_MODIFY_SCORE,
    RB_ACTION_MODIFY_REQUIRED_HEARTS,
    RB_ACTION_SET_BLADE_TYPE,
    RB_ACTION_SET_BLADE_COUNT,
    RB_ACTION_SET_HEART_TYPE,
    RB_ACTION_SPECIFY_HEART_COLOR,
    RB_ACTION_CHOOSE_REQUIRED_HEARTS,
    RB_ACTION_SEQUENTIAL,
    RB_ACTION_CONDITIONAL_ALTERNATIVE,
    RB_ACTION_CONDITIONAL_ON_RESULT,
    RB_ACTION_CONDITIONAL_ON_OPTIONAL,
    RB_ACTION_RESTRICTION,
    RB_ACTION_ACTIVATION_RESTRICTION,
    RB_ACTION_MODIFY_LIMIT,
    RB_ACTION_SHUFFLE,
    RB_ACTION_RE_YELL,
    RB_ACTION_CUSTOM,
    RB_ACTION_DO_NOTHING,
    RB_ACTION_CHOICE,
    RB_ACTION_REPEAT_PROCEDURE,
    RB_ACTION_DISCARD_UNTIL_COUNT,
    RB_ACTION_ALL_BLADE_TIMING,
    RB_ACTION_REDUCE_LIVE_CARD_SET_LIMIT,
    RB_ACTION_CHOOSE_TARGET_PLAYER,
    RB_ACTION_PLAY_BATON_TOUCH,
    RB_ACTION_MODIFY_REQUIRED_HEARTS_GLOBAL,
    RB_ACTION_MODIFY_YELL_COUNT,
    RB_ACTION_ACTIVATION_COST,
    RB_ACTION_PERFORM_YELL,
    RB_ACTION_CONDITIONAL_OPTIONAL,
    RB_ACTION_COMPOUND_ACTION,
    RB_ACTION_OPPONENT_ACTION,
    RB_ACTION_ACTION_BY,
    RB_ACTION_SEQUENTIAL_COST,
    RB_ACTION_CHOICE_CONDITION,
    RB_ACTION_ENERGY_CONDITION,
    /* Appended, so nothing above renumbers. RbGeneratedAction.action_type is
     * only ever compared symbolically against these constants, never persisted
     * or serialised, so the new ordinals are safe.
     * engine/src/ability/enums.rs:332 — a REPLACEMENT rule resolved once at
     * placement by GameState::replacement_appear_wait_applies (turn/phases.rs:
     * 1281), NOT a dispatch arm: dispatch.rs:126 is `=> Ok(())`. */
    RB_ACTION_REPLACEMENT_APPEAR_WAIT,
    /* engine/src/ability/enums.rs:340 — a counting WEIGHT consumed by
     * GameState::weighted_zone_count (core/game_state/modifiers.rs:259, via
     * condition/card.rs:2124), not a dispatch arm: dispatch.rs:129 is `=> Ok(())`. */
    RB_ACTION_COUNT_AS_MULTIPLE,
    /* engine/src/ability/enums.rs:189 — a CONTINUOUS grant recorded as the
     * owner marker mods.orange_blade_grant[seat] (ability/effects/blade.rs:148);
     * qualifying revealed cards are decided lazily at each read site. */
    RB_ACTION_GRANT_BLADE_HEART,
    /* engine/src/ability/enums.rs:194 — recolour a member's hearts from the
     * listed source colours into heart_color (ability/effects/heart.rs:320). */
    RB_ACTION_TRANSFORM_HEART_COLORS,
    /* C wire aliases with NO Rust ActionType counterpart. They are kept last so
     * ordinals 0..RB_ACTION_TRANSFORM_HEART_COLORS stay 1:1 with Rust. The C
     * choice-resume path builds an AbilityEffect whose action is
     * pending.target, and tests/state_effects drive the state.c handlers
     * through rb_executor_execute with these strings. */
    RB_ACTION_ENERGY_PLACEMENT,
    RB_ACTION_ENERGY_STATE_CHANGE
} RbActionType;

/* RbOperator helpers (condition.rs:267-302). */
int rb_operator_from_str(const char *s);
const char *rb_operator_to_str(int op);

/* ZoneId helpers (core/types.rs:851-953). from_str is strict (returns -1 for
   None, incl. "unknown"); from_source_str maps misses to RB_CORE_ZONE_UNKNOWN. */
int rb_core_zone_from_str(const char *s);
int rb_core_zone_from_source_str(const char *s);
const char *rb_core_zone_to_str(int z);
int rb_core_zone_equivalent(int a, int b);

int rb_action_type_from_str(const char *s);
const char *rb_action_type_to_str(int at);

static inline int rb_effect_action_type(const AbilityEffect *e) {
    if (!e || !e->action_type_valid || e->action_type < 0) return RB_ACTION_CUSTOM;
    return e->action_type;
}

static inline int rb_effect_source_zone(const AbilityEffect *e) {
    if (!e || !e->source_zone_valid) return -1;
    return e->source_zone_id;
}

static inline int rb_effect_dest_zone(const AbilityEffect *e) {
    if (!e || !e->dest_zone_valid) return -1;
    return e->dest_zone_id;
}

/* Canonical string views of the typed fields; NULL when absent. Callers can
 * use these exactly like the old char *fields (static ROM strings, no free). */
static inline const char *rb_effect_action_str(const AbilityEffect *e) {
    if (!e || !e->action_type_valid || e->action_type < 0) return NULL;
    return rb_action_type_to_str(e->action_type);
}

static inline const char *rb_effect_source_str(const AbilityEffect *e) {
    int z = rb_effect_source_zone(e);
    return z < 0 ? NULL : rb_core_zone_to_str(z);
}

static inline const char *rb_effect_dest_str(const AbilityEffect *e) {
    int z = rb_effect_dest_zone(e);
    return z < 0 ? NULL : rb_core_zone_to_str(z);
}

/* Typed setters for hand-built stack effects (tests and C-only shims). */
void rb_effect_set_action_str(AbilityEffect *e, const char *s);
void rb_effect_set_source_str(AbilityEffect *e, const char *s);
void rb_effect_set_dest_str(AbilityEffect *e, const char *s);

/* Rule 9 gives the rule meaning of several of these: MOVEMENT / HAS_MOVED /
   NOT_MOVED are the 領域移動誘発 family (9.7.4), APPEARANCE is 登場 (11.5),
   OPPONENT_LIVE_SUCCESS is ライブ成功時 (11.7), STATE_CHANGE tracks the
   アクティブ/ウェイト configuration state (4.3.2). The rest are engine-internal
   condition shapes with no single rule entry. */
typedef enum {
    RB_CONDTYPE_COMPOUND = 0,
    RB_CONDTYPE_COMPARISON,
    RB_CONDTYPE_LOCATION,
    RB_CONDTYPE_CARD_COUNT,
    RB_CONDTYPE_CARD_BLADE,
    RB_CONDTYPE_GROUP,
    RB_CONDTYPE_POSITION,
    RB_CONDTYPE_APPEARANCE,
    RB_CONDTYPE_TEMPORAL,
    RB_CONDTYPE_STATE,
    RB_CONDTYPE_ENERGY_STATE,
    RB_CONDTYPE_MOVEMENT,
    RB_CONDTYPE_ABILITY_FILTER,
    RB_CONDTYPE_OR,
    RB_CONDTYPE_ANY_OF,
    RB_CONDTYPE_SCORE_THRESHOLD,
    RB_CONDTYPE_CHOICE,
    RB_CONDTYPE_POSITION_CHANGE,
    RB_CONDTYPE_STATE_CHANGE,
    RB_CONDTYPE_OPPONENT_CHOICE,
    RB_CONDTYPE_OPPONENT_LIVE_SUCCESS,
    RB_CONDTYPE_COMPLEX,
    RB_CONDTYPE_NO_EXCESS_HEART,
    RB_CONDTYPE_OTHERWISE,
    RB_CONDTYPE_NOT_MOVED,
    RB_CONDTYPE_HAS_MOVED,
    RB_CONDTYPE_RESOURCE,
    RB_CONDTYPE_ACTION_SUCCESS,
    RB_CONDTYPE_ALL_COST_COMPARISON,
    RB_CONDTYPE_HIGHEST_COST_ON_STAGE,
    RB_CONDTYPE_BOTH,
    RB_CONDTYPE_ALL_REVEALED_MATCH_HEART_COLOR,
    RB_CONDTYPE_CUSTOM
} RbConditionType;

typedef enum {
    RB_STK_CHOICE = 0,
    RB_STK_CHOICE_STRING,
    RB_STK_PAY_OPTIONAL_COST_SKIP_OPTIONAL_COST,
    RB_STK_DOUBLE_BATON_TOUCH,
    RB_STK_PRIMARY_ALTERNATIVE,
    RB_STK_APPLY_REPLACEMENT,
    RB_STK_CHOOSE_REQUIRED_HEARTS,
    RB_STK_POSITION_DESTINATION,
    RB_STK_HEART_COLOR,
    RB_STK_CHOICE_TYPE,
    RB_STK_CHOICE_CONDITION,
    RB_STK_CONDITIONAL_OPTIONAL,
    RB_STK_DRAW_ANY_NUMBER,
    RB_STK_ORDER,
    RB_STK_SELF_OR_OPPONENT,
    RB_STK_PAY_COST_ALL_DISCARD
} RbSelectTargetKind;

/* Rule 2.2.2: MEMBER_CARD / LIVE_CARD / ENERGY_CARD are the three card types
   (メンバー 2.2.2.2, ライブ 2.2.2.1, エネルギー 2.2.2.3); OTHER is the engine's
   catch-all value. */
typedef enum {
    RB_ECT_MEMBER_CARD = 0,
    RB_ECT_LIVE_CARD,
    RB_ECT_ENERGY_CARD,
    RB_ECT_OTHER
} RbEffectCardType;

/* Rule 4.3.2: a card with a configuration state is either アクティブ状態
   (4.3.2.1) or ウェイト状態 (4.3.2.2); OTHER is an engine value outside
   4.3.2's two states. */
typedef enum {
    RB_ES_ACTIVE = 0,
    RB_ES_WAIT,
    RB_ES_OTHER
} RbEffectState;

/* TargetPlayer helpers */
int rb_target_player_from_str(const char *s);
const char *rb_target_player_to_str(int tp);
const char *rb_target_player_as_str(int tp);

/* ActionType helpers */
const char *rb_action_type_label(int at);
int rb_action_type_default(void);

/* ConditionType helpers */
int rb_condition_type_from_str(const char *s);
const char *rb_condition_type_to_str(int ct);

/* SelectTargetKind helpers */
int rb_select_target_kind_from_str(const char *s);
const char *rb_select_target_kind_to_str(int stk);

/* EffectCardType helpers */
int rb_effect_card_type_from_str(const char *s);
const char *rb_effect_card_type_as_str(int ect);
RbEffectCardType rb_effect_card_type_default(void);

/* EffectState helpers */
int rb_effect_state_from_str(const char *s);
const char *rb_effect_state_as_str(int es);
RbEffectState rb_effect_state_default(void);

/* AbilityZone helpers (RbAbilityZone enum declared above) */
int rb_ability_zone_from_str(const char *s);
const char *rb_ability_zone_to_str(int z);
const char *rb_ability_zone_as_str(int z);
int rb_ability_zone_from_source_str(const char *s);

/* Rule 4 (領域): a zone is a pile of cards (4.1); section 4 defines the ones
   these bags model -- hand 4.11, main deck 4.8, stage/member areas 4.4/4.5,
   energy zone 4.7, energy deck 4.9, live card zone 4.6, success live zone 4.10,
   waitroom 4.12, exclusion zone 4.13, resolution zone 4.14. */
/* A zone is just a bag of card indices (card_no index into the database).
   Card ids are < RB_MAX_CARD_IDS (4096), so int16_t is exact (Rust uses i16
   card ids in its hot structures). Halves every bag in RbPlayer/GameState:
   RbBag 2052 -> 1028 B, 24 bags across the two players + GameState = ~24 KB. */
typedef struct {
    int16_t cards[RB_MAX_ZONE];
    int n;
} RbBag;

/* A hand is just a bag of card indices (mirrors engine/src/core/player.rs
    Player::hand: Hand — the C engine models every card collection as an RbBag,
    so RbHand is a named alias for readability at call sites). */
typedef RbBag RbHand;

/* Rule 4.5.2: the stage is three member areas (4.5.2.1); cards stacked under a
   member are its 下にあるカード (4.5.5.1). */
typedef struct {
    RbBag     hand;
    RbBag     deck;
    int16_t   stage[RB_STAGE_SIZE];   /* card_no index or -1 */
    int       stage_wait[RB_STAGE_SIZE]; /* 1 if member is in "wait" state */
    RbBag     under_cards[RB_STAGE_SIZE]; /* cards placed under each stage member */
    RbBag     energy;                 /* energy cards in energy zone */
    RbBag     energy_deck;            /* energy deck (draw pile for energy) */
    int       energy_active;          /* count of active energy */
    RbBag     live;                   /* live card zone */
    RbBag     success;                /* success live card zone */
    RbBag     discard;                /* waitroom */
    int       deck_refreshed_this_turn; /* Rule 10.2.2.1 mid-effect refresh flag */
    int       score;
    int       life;                   /* life points (HP)  Etracked for parity with Rust engine */
    int       hearts[RB_MAX_HEARTS]; /* hearts-by-color on this player */
    int       yell_note_icons;        /* hearts produced during performance */
    int       yell_from_bottom;       /* G8: yell reveal from deck bottom (tracking.rs) */
} RbPlayer;

/* Rule 7 (ゲームの進行): the first attacker is decided at 6.2.1.4 and the
   opening hands / mulligan at 6.2.1.5-6.2.1.6 (OPENING, MULLIGAN_*). Each
   normal phase then runs ACTIVE 7.4, ENERGY 7.5, DRAW 7.6, MAIN 7.7 (7.3.3),
   followed by the live phase (7.8): LIVE_SET 8.2, PERFORMANCE 8.3, VICTORY
   8.4. The _SECOND variants are the second attacker's half of 8.2.4 and
   8.3.2.1. */
typedef enum {
    RB_PHASE_RPS = 0,
    RB_PHASE_OPENING,     /* draw opening hands + mulligan */
    RB_PHASE_ACTIVE,      /* activate wait members */
    RB_PHASE_ENERGY,      /* draw 1 energy card */
    RB_PHASE_DRAW,        /* draw 1 card */
    RB_PHASE_MAIN,        /* play cards / activate abilities */
    RB_PHASE_LIVE_SET,    /* choose live cards */
    RB_PHASE_PERFORMANCE, /* yell + heart resolution */
    RB_PHASE_VICTORY,     /* success determination + turn rollover */
    RB_PHASE_DONE,
    RB_PHASE_MULLIGAN_FIRST,
    RB_PHASE_MULLIGAN_SECOND,
    RB_PHASE_LIVE_SET_SECOND,
    RB_PHASE_PERFORMANCE_SECOND
} RbPhase;

const char *rb_phase_name(int phase);
const char *rb_rps_choice_name(int choice);
void rb_push_rps_log(struct GameState *g, int p1, int p2, const char *winner_str);

/* ── Turn-phase grouping (mirrors engine/src/core/types.rs::TurnPhase) ──
    Used to classify the broad phase of a turn: first-attacker normal play,
    second-attacker normal play, or the Live/performance phase. */
/* Rule 7.3.2.1: a normal phase is the 先攻通常フェイズ or the 後攻通常フェイズ
   (the first/second attacker as turn player); the live phase is 7.8 (section
   8). */
typedef enum {
    RB_TURNP_NORMAL_FIRST = 0,
    RB_TURNP_NORMAL_SECOND,
    RB_TURNP_LIVE
} RbTurnPhase;

/* ── Game result (mirrors engine/src/core/types.rs::GameResult) ── */
/* Rule 1.2 (ゲームの勝敗): 1.2.1.1 awards the win at 3+ success live cards
   (opponent at 2 or fewer), 1.2.1.2 makes 3+ vs 3+ a draw, and 1.2.3 covers
   concession. 8.4.13 reassigns first/second attacker each live. */
typedef enum {
    RB_RESULT_FIRST_ATTACKER_WINS = 0,
    RB_RESULT_SECOND_ATTACKER_WINS,
    RB_RESULT_DRAW,
    RB_RESULT_ONGOING
} RbGameResult;

/* ── Ability trigger kinds (mirrors engine/src/core/types.rs::AbilityTrigger) ──
    The trigger verb is still carried as a string on Ability::triggers, but this
    enumeration gives the canonical set of trigger categories the engine knows. */
/* Rule 11: DEBUT 11.5, LIVE_START 11.6, LIVE_SUCCESS 11.7; ACTIVATION / AUTO /
   CONSTANT are the 9.1.1 ability kinds. */
typedef enum {
    RB_TRIGGER_ACTIVATION = 0,
    RB_TRIGGER_DEBUT,
    RB_TRIGGER_LIVE_START,
    RB_TRIGGER_LIVE_SUCCESS,
    RB_TRIGGER_CONSTANT,
    RB_TRIGGER_AUTO
} RbAbilityTrigger;

/* ── Modifier/ability duration (mirrors engine/src/core/types.rs::Duration) ──
    Note: the resolver's temporary-effect expiry uses the RB_TEMP_* integer
    constants (see RbTempEffect::dur) which correspond to the first three
    variants; AsLongAs/Unless are conditions, not expiry kinds. */
/* Rule 9.2.1.2: a 継続効果 lasts for an explicit period ("このゲーム中" when none
   is given); 8.4.11 expires the turn- and live-scoped ones at the end of the
   live phase. */
typedef enum {
    RB_DURATION_LIVE_END = 0,
    RB_DURATION_THIS_TURN,
    RB_DURATION_THIS_LIVE,
    RB_DURATION_PERMANENT,
    RB_DURATION_AS_LONG_AS,
    RB_DURATION_UNLESS
} RbDuration;

/* ── Choice / ability queue (engine/src/ability/choice.rs + ability_queue.rs) ── */
/* Rule 9.6.3: the cards / players an effect asks for are chosen while it
   resolves; 9.6.3.1 makes the count mandatory where possible and 9.6.3.1.1
   allows 0..N for a "～まで選び". */
typedef enum {
    RB_CHOICE_NONE = 0,
    RB_CHOICE_SELECT_CARD,
    RB_CHOICE_SELECT_TARGET, /* pay_skip / position|destination / double_baton etc. */
    RB_CHOICE_SELECT_HEART_COLOR,
    RB_CHOICE_SELECT_POSITION, /* stage position selection */
    RB_CHOICE_SELECT_AUTO_ABILITY /* auto-ability ordering */
} RbChoiceKind;

/* R4c-core: Rust's Choice / ChoiceRoute / AwaitingChoice are typed enums;
   C used a bare int mode tag (0..6, 99) stamped by ~60 producers and decoded
   by a ladder in choice.c. Every producer now stamps a named route; the
   numeric values are unchanged so the translation is semantic, not a
   behaviour change. */
typedef enum {
    RB_RESUME_DIRECT       = 0,  /* dispatch by typed choice kind / result */
    RB_RESUME_POSITION     = 1,  /* stage position / placement answer */
    RB_RESUME_LOOK_POOL    = 2,  /* looked_at / select-from-pool answer */
    RB_RESUME_AUTO_ABILITY = 3,  /* Rule 9.5.3.2 ordering answer */
    RB_RESUME_DRAW_GATE    = 4,  /* optional draw yes/no */
    RB_RESUME_KEEP_SHUFFLE = 5,  /* keep / shuffle decision */
    RB_RESUME_CONTINUE_SIBLINGS = 6  /* looked-at move continuation */
} RbResumeRoute;

/* R4 exact Rust Choice discriminant (engine/src/ability/types.rs:94).
   `RbChoiceKind` above is the legacy 6-kind C router surface; `variant` is
   the 1:1 7-variant Rust shape stamped by every producer (0 = UNSET so
   memset-zeroed legacy producers derive cleanly via rb_choice_variant).
   Never emit a non-Rust variant. */
typedef enum {
    RB_CHOICE_VAR_UNSET = 0,
    RB_CHOICE_VAR_SELECT_CARD = 1,
    RB_CHOICE_VAR_SELECT_TARGET = 2,
    RB_CHOICE_VAR_SELECT_POSITION = 3,
    RB_CHOICE_VAR_SELECT_HEART_COLOR = 4,
    RB_CHOICE_VAR_SELECT_HEART_TYPE = 5,
    RB_CHOICE_VAR_SELECT_AUTO_ABILITY = 6,
    RB_CHOICE_VAR_SELECT_LIVE_SUCCESS = 7
} RbChoiceVariant;

/* ── AutoAbilityOption (engine/src/ability/types.rs:313-318) ───────────────
   Rust:
       pub struct AutoAbilityOption {
           pub card_name: String,
           pub ability_text: String,
           pub queue_index: usize,
           pub card_id: Option<i16>,
       }

   ONE producer: core/game_state/abilities.rs:1755-1788, the Rule 9.5.3 branch
   of process_player_abilities_depth — when two or more standby auto abilities
   of the SAME player are available it builds `options` from the available queue
   entries and hands them to `Choice::SelectAutoAbility`
   (types.rs:214-228). ONE consumer of the answer:
   `ChoiceResult::AutoAbilitySelected { queue_index }` (types.rs:331).

   `card_id` is `Option<i16>`, not `i16`: a gained/spawned ability is enqueued
   with no card id (the `Option` is None), so `has_card_id` carries the
   discriminant and `card_id` is meaningless when `has_card_id` is 0.

   The capacity is RB_MAX_AUTO_ABILITY_OPTIONS, exactly RB_QUEUE_DEPTH because
   the list can never be longer than the queue it is built from (rule_9_5_3
   pins their equality); that is why the emitter can bound it without a dynamic
   allocation and why the answer path can index it directly. */
#ifndef RB_QUEUE_DEPTH
/* Capacity of the entry stack. Rust's AbilityQueue is a Vec (unbounded); this
   is a C-only bound. MEASURED 2026-12-23 across the full suite (high-water
   probe at every n_entries increment): max 8 live entries, in
   condition_evaluation; the full-match runner peaked at 4. 16 was 2x the
   measured maximum; 12 keeps 50% headroom and costs 4 x sizeof(RbQueueEntry)
   less per GameState. */
#define RB_QUEUE_DEPTH 12
#endif
#define RB_MAX_AUTO_ABILITY_OPTIONS RB_QUEUE_DEPTH
#define RB_AUTO_ABILITY_NAME_SZ     48
#define RB_AUTO_ABILITY_TEXT_SZ     192
typedef struct {
    char card_name[RB_AUTO_ABILITY_NAME_SZ];
    char ability_text[RB_AUTO_ABILITY_TEXT_SZ];
    int  queue_index;
    int  card_id;
    int  has_card_id;
} AutoAbilityOption;

/* ChoiceRoute  Emirrors engine/src/ability/types.rs::ChoiceRoute. Tags which
   cost/choice gate produced a pending choice so resume can route correctly. */
typedef enum {
    RB_ROUTE_NONE = 0,
    RB_ROUTE_OPTIONAL_COST,   /* pay/skip an optional cost */
    RB_ROUTE_CHOICE_COST,     /* a ChoiceCondition cost option */
    RB_ROUTE_SELECT_CARDS,    /* select_cards / look_and_select */
    RB_ROUTE_SELECT_TARGET,   /* select_target (position/destination) */
    RB_ROUTE_CONDITIONAL_CHOICE
} RbChoiceRoute;

/* ── Full ChoiceRoute with all Rust variants (including Raw) ─────────── */
typedef enum {
    RB_ROUTEK_CHOICE      = 0,
    RB_ROUTEK_CHOICE_STRING,
    RB_ROUTEK_CHOICE_COST,
    RB_ROUTEK_OPTIONAL_COST,
    RB_ROUTEK_CHANGE_STATE,
    RB_ROUTEK_RAW
} RbChoiceRouteKind;

/* ── StageSelectIntent (mirrors engine/src/ability/types.rs::StageSelectIntent) */
typedef enum {
    RB_SSI_CHANGE_STATE_WAIT = 0,
    RB_SSI_UNDER_MEMBER_MOVE = 1,
    RB_SSI_COLLECT_TARGETS   = 2
} RbStageSelectIntent;

/* ── RbChoiceResultKind (mirrors engine/src/ability/types.rs::ChoiceResult) */
typedef enum {
    RB_CR_CARD_SELECTED     = 0,
    RB_CR_TARGET_SELECTED   = 1,
    RB_CR_POSITION_SELECTED = 2,
    RB_CR_HEART_COLOR       = 3,
    RB_CR_HEART_TYPE        = 4,
    RB_CR_AUTO_ABILITY      = 5,
    RB_CR_LIVE_SUCCESS      = 6,
    RB_CR_SKIP              = 7
} RbChoiceResultKind;

/* ── RbExecutionContextKind (mirrors engine/src/ability/types.rs::ExecutionContext) */
typedef enum {
    RB_EC_NONE                = 0,
    RB_EC_SINGLE_EFFECT       = 1,
    RB_EC_LOOK_AND_SELECT     = 2,
    RB_EC_MOVE_CARDS_POSITION = 3
} RbExecutionContextKind;

/* ── RbLookAndSelectStepKind (mirrors engine/src/ability/types.rs::LookAndSelectStep) */
typedef enum {
    RB_LAS_LOOK     = 0,
    RB_LAS_SELECT   = 1,
    RB_LAS_FINALIZE = 2
} RbLookAndSelectStepKind;

/* ── AbilityError codes — mirrors engine/src/ability/types.rs::AbilityError */
/* The rule reasons behind the common refusals: 9.4.2.3 (a cost that cannot be
   paid in full is not paid at all) and 9.6.3.1.2 (a selection that cannot reach
   its required count cannot be played). */
typedef enum {
    RB_AE_NO_MEMBER_IN_TARGET_AREA = 0,
    RB_AE_AREA_LOCKED,
    RB_AE_BATON_TOUCH_PROTECTION,
    RB_AE_INSUFFICIENT_ENERGY,
    RB_AE_INVALID_HAND_INDEX,
    RB_AE_NOT_MEMBER_CARD,
    RB_AE_CARD_NOT_FOUND,
    RB_AE_CANNOT_PLACE,
    RB_AE_GENERIC,
    RB_AE_ZONE_FULL,
    RB_AE_OTHER
} RbAbilityError;

/* QueueState  Emirrors engine/src/ability_queue.rs::QueueState FSM. */
typedef enum {
    RB_QUEUE_IDLE = 0,
    RB_QUEUE_RESOLVING,
    RB_QUEUE_PAYING_COST,
    RB_QUEUE_AWAITING_CHOICE,
    RB_QUEUE_DRAINING
} RbQueueState;

/* Forward declarations for types defined in choice.c */
typedef struct RbAbilityResolver RbAbilityResolver;
typedef struct RbSelectionContext RbSelectionContext;

/* ── Flat pending-choice struct (used by RbAbilityQueue.pending) ─────── */
typedef struct {
    RbChoiceKind kind;
    char zone[32];
    char card_type[32];
    int  count;
    int  allow_skip;
    char target[64];
    /* 256, not 512: measured longest pending descriptions over the full gate +
       soak corpus are 118 (base), 79 (en), 114 (ja), so 256 is >2x headroom
       (2026-12-23 [MEM_PEAK_QUEUE]). */
#if RB_FEAT_DESC_TEXT
    char description[256];
    char description_en[256];
    char description_ja[256];
#else
    /* Display text stripped on low-RAM console builds: [1] keeps member names
       compiling (all writers bound via sizeof) with 3 B instead of 768 B. */
    char description[1];
    char description_en[1];
    char description_ja[1];
#endif
    RbChoiceRoute route;
    char filter_group[32];
    /* Candidate SLOT indices, each < RB_MAX_ZONE (128), so int16 is exact.
       Was `int` (2026-12-23 RAM audit): halving the element width halved this
       member. RbChoice is embedded ONCE in GameState (queue.pending); the
       per-queue-entry pending_choice copy measured 0W/0R and was removed
       (RAM audit addendum 3). */
    int16_t filtered_indices[RB_MAX_ZONE];
    int  n_filtered_indices;
    int  filter_heart;
    char heart_options[8][24];
    int  n_heart_options;
    int  cost_limit;
    char cost_limit_op[8];
    int  cost_total;
    char cost_total_op[8];
    char characters[16][32];
    int  n_characters;
    char target_player_id[16];
    int  blind;
    int  is_reveal;
    int  actor;  /* 0=p1, 1=p2 - which player made the choice */
    /* Rule 9.5.3 ordering options (types.rs:216 `options: Vec<AutoAbilityOption>`).
       APPENDED after `actor` — see the append rule above this file's header.

       What is retained here is deliberately NOT a copy of the AutoAbilityOption
       values. The answer path is rb_resolver_handle_auto_ability_selection
       (src/ability/choice.c), which resolves a selection as `queue.cur +
       selected` with a fallback to `selected` as an ABSOLUTE index; the emitter
       therefore sets `queue.cur = 0` before parking (see
       rb_emit_auto_ability_choice in src/core/game_state_abilities.c), which
       makes `selected` the absolute queue index and lands the chosen entry at
       the head of the queue — exactly Rust's outcome, where the following scan
       re-derives `first` over the reordered queue. So the ABSOLUTE indices are
       all that has to survive the pause, and 16 ints instead of 16 full structs
       keeps this struct ~3.4 KB smaller. It is the single active prompt
       (queue.pending), so this is the only copy left.

       `n_auto_options == 0` for the OTHER producer of
       RB_CHOICE_SELECT_AUTO_ABILITY (the Rule 8.4.7 live-success list), which
       does not use this field. */
    int16_t auto_option_queue_index[RB_MAX_AUTO_ABILITY_OPTIONS];
    int  n_auto_options;
    /* Rust Choice::SelectCard carries `cost_values: Option<Vec<u8>>`
       (cost/handlers.rs:1306 `.cost_values(cost.cost_values_any().cloned())`):
       the printed 「コスト10か20」 filter the ANSWER side enforces. The C had
       no member, so a reveal cost accepted any hand card. */
    int16_t cost_values[16];
    int  n_cost_values;
    /* Rust Choice::SelectCard carries `picker: Option<String>` and the queue's
       seat routing reads it FIRST (core/game_state/abilities/mod.rs:369-390):
       picker "opponent" answers at the other seat, "self" at the entry owner,
       and only without a picker does the target-based `targets_opponent`
       heuristic apply. The C routed purely on the ZONE OWNER
       (target_player_id), which is inverted for both reveal shapes: Q176
       reveals YOUR hand and the OPPONENT picks, PR-014 reveals the OPPONENT's
       hand and YOU pick. APPENDED. */
    char picker[32];
    /* The effect's `multiple_targets` flag, carried to the ANSWER: the energy
     * -> under_member placement distributes one card per host when set
     * (move/handlers.rs:1368-1385 reads the entry effect, which is gone by
     * answer time). Appended; 0 elsewhere. */
    int  multiple_targets;
    /* The host plan of a multiple_targets energy placement, resolved at
     * PROMPT time (when the effect and activating card are still in scope):
     * this member first, then one other stage member matching the printed
     * group filter. -1 = no host (surplus returns to the energy deck). */
    int  under_hosts[RB_STAGE_SIZE];
    int  n_under_hosts;
    /* Any-number cap carried to the ANSWER. Rust re-asks an any_number hand
       COST only while `selection.moved_cards.len() < cost_max_cap`, where
       cost_max_cap is read from the current queue entry's cost
       (choice/payment.rs:311-316). The C inline-activation path has no queue
       entry (measured: n=0 at the prompt), so the cost is unreachable when the
       answer runs; the producer copies its count here and the re-prompt reads
       it. 0 = no cap (memset-safe: a zero cap is meaningless, the prompt would
       not be raised). APPENDED. */
    int  max_count;
    /* APPENDED. This SelectTarget is MoveCardsPosition's deck top/bottom
       placement: Rust raises it as `Choice::SelectTarget { target:
       "position|destination", options: [deck_top, deck_bottom] }`
       (move/position.rs:428-528), so `target` carries Rust's label and THIS
       flag is what routes the answer to the deck-placement arm
       (choice.c rb_resume_with_choice_indices_impl mode==1). Before it, the C
       used the literal target "deck_top_or_bottom" as both the label and the
       routing key, which contradicted Rust's label. */
    int  is_deck_placement;
    /* R4: exact 7-variant Rust Choice discriminant. 0 = RB_CHOICE_VAR_UNSET
       so memset-zeroed legacy choices derive cleanly from kind/target;
       producers stamp explicitly via rb_choice_set_variant. APPENDED. */
    uint8_t variant;
    /* Continuation route owned by THIS pending choice (Track C slice 1).
       Replaces the old resolver scratch route and its accessors: rb_emit_choice
       zeroes the choice to RB_RESUME_DIRECT and producers stamp their route
       onto the prompt they raise, so a route can never go stale across prompts.
       APPENDED. */
    RbResumeRoute resume_route;
} RbChoice;
RbChoiceVariant rb_choice_variant(const RbChoice *ch);
const char     *rb_choice_variant_name(RbChoiceVariant v);
void            rb_choice_set_variant(RbChoice *ch, uint8_t variant);

/* ── Queue entry (mirrors engine/src/ability/ability_queue.rs::AbilityQueueEntry) ── */
/* ── Owned dynamic int16 vector (Track F) ────────────────────────────────────
   Used by the resolver selection / continuation lists and per-entry trigger
   snapshots (Rust Vec<i16>). Every zeroed struct is valid (v == NULL, n == 0,
   cap == 0). `n` is the number of live elements; capacity grows geometrically
   and allocation failure prints [ALLOC_FAIL] and aborts — there is no
   fixed-capacity drop. rb_i16vec_clear keeps the allocation for reuse;
   rb_i16vec_free releases it and zeroes the handle. A shallow struct copy
   aliases the array: use rb_i16vec_copy for an independent value copy. */
typedef struct { int16_t *v; int n; int cap; } RbI16Vec;
void rb_i16vec_clear(RbI16Vec *a);
void rb_i16vec_free(RbI16Vec *a);
void rb_i16vec_reserve(RbI16Vec *a, int need);
void rb_i16vec_push(RbI16Vec *a, int value);
void rb_i16vec_assign(RbI16Vec *a, const int16_t *src, int n);
void rb_i16vec_assign_int(RbI16Vec *a, const int *src, int n);
void rb_i16vec_copy(RbI16Vec *dst, const RbI16Vec *src);

/* Owned dynamic string vector (Rust Vec<String>), used for
   RbResolverSelection.chosen_names. Entries are heap copies owned by the
   vector; clear/free release them. */
typedef struct { char **v; int n; int cap; } RbStrVec;
void rb_strvec_clear(RbStrVec *a);
void rb_strvec_free(RbStrVec *a);
void rb_strvec_push_dup(RbStrVec *a, const char *s);
void rb_strvec_copy(RbStrVec *dst, const RbStrVec *src);

/* Non-owning view of arena-owned AbilityEffect* roots (resolver.awaiting):
   P2 step 7 moved ownership to GameState.effect_arena, so clear/free drop the
   pointer list only and never release the effects themselves. The vector
   storage still grows on demand and is freed with the owning resolver. */
typedef struct { AbilityEffect **v; int n; int cap; } RbEffectPtrVec;
void rb_effectptrvec_clear(RbEffectPtrVec *a);
void rb_effectptrvec_free(RbEffectPtrVec *a);
int  rb_effectptrvec_reserve(RbEffectPtrVec *a, int need);

/* Named condition-cache entry (Rust condition_cache: Vec<(Condition, bool)>). */
typedef struct {
    const Condition *cond;
    const char      *text;
    int16_t          val;
} RbCondCacheEntry;

/* ── R3f inline per-entry resolver state (Option<Box<AbilityResolver>> twin) ──
   EMBEDDED in RbQueueEntry (and GameState.inline_resolver for unqueued host
   entry points) rather than heap-allocated: one object, one lifetime, no lazy
   new/free. When an unqueued resolution pushes its first queue entry,
   rb_resolver_handoff_to_entry() MOVES inline_resolver into that entry and
   resets inline_resolver -- the C twin of Rust's Option::take at
   turn/actions/mod.rs:1705-1716,1884. rb_cur_resolver(g) is the ONE accessor;
   the resolver survives cost payment, move triggers and prompt round-trips
   and dies with its queue entry. List fields are owned RbI16Vec/RbStrVec /
   condition-cache storage: rb_resolver_state_reset clears them in place
   (reusing capacity), rb_resolver_state_free releases them, and
   rb_resolver_state_move transfers ownership and zeroes the source. */
/* Worst case choice_offer_sig: "skip=1;" (7) + "[0]" (3) + description
   (char[512], 511 printable) + NUL = 522, rounded up to 544. */
#define RB_CHOICE_SIG_MAX     544

typedef struct RbResolverOwner {
    int root_effect_id;
    int current_effect_id;
    int host_cid;
} RbResolverOwner;

typedef struct RbResolverSession {
    int activating_card_id;
    int master_id;
    int player;
    int actor;
    int16_t cost_paid;
    int8_t is_select;
    int8_t active;
} RbResolverSession;

typedef struct { int member_id; int dest_area; int from_area; } RbFormationSlot;

typedef struct RbResolverInFlight {
    uint8_t context_tag; /* 0 None, 1 SingleEffect, 2 LookAndSelect, 3 MoveCardsPosition */
    int16_t card_id;
    int8_t  state_change;
    int8_t  source_zone;
    int     target;
    int16_t deferred_conditional_gate;
    int16_t cancel_remaining_commands;
    int16_t sub_choice_created;
    int     spawn_target;
    int8_t  discard_order_any;
    AbilityEffect *resume_eff;
    /* Pending effect continuation (was RbAbilityQueue.deferred, shared queue
       scratch): the effect re-run when the open prompt closes on the inline
       activation path. Lives on the owning resolver like resume_eff so two
       nested prompts cannot overwrite each other. */
    AbilityEffect *deferred_eff;
    /* Saved effect for a CollectTargets / target-selection prompt (was
       RbAbilityQueue.target_selection_eff shared queue scratch). Owned by the
       resolver like deferred_eff so a nested prompt cannot clobber it. */
    AbilityEffect *target_selection_eff;
    /* Non-owning: the effect that owns the SelectCard answer currently being
       dispatched (Rust AbilityResolver::answering_effect -> of_pending_choice).
       Set by the answer dispatcher for the handler call only; the C answer
       wrapper clears resume_eff/deferred_eff before dispatch, so the handler
       would otherwise lose the effect the reveal epilogue must inspect. */
    const AbilityEffect *answering_eff;
    int     resume_host;
} RbResolverInFlight;

typedef struct RbResolverAwaiting {
    int16_t reprompt;
    RbI16Vec deferred_costs;
    RbI16Vec repeat_actions;
    /* Non-owning views of arena-owned effect roots (P2 step 7): Rust
       AbilityResolver pending_deferred_costs / pending_repeat_actions plus the
       C-only paused_cmd_keep lifetime guard, per resolver so nested prompts
       cannot overwrite each other's parked clones. The arena is the single
       owner; clearing a vector never frees an effect. */
    RbEffectPtrVec pending_deferred_costs;
    RbEffectPtrVec pending_repeat_actions;
    RbEffectPtrVec paused_cmd_keep;
    /* P2 step 9: ConditionalChoice::Effects option list and the per-card
       reprompt flag (Rust resolver.awaiting.choice), moved off RbAbilityQueue
       so a prompt's option effects are owned by the resolution that raised it.
       Each option is an independent deep clone freed by the resolver's
       reset/free/move lifecycle. */
    AbilityEffect **choice_options;
    int            choice_options_n;
    int            choice_options_cap;
    int            choice_reprompt_pending;
    RbChoice discard_def_reprompt;
    int8_t   discard_def_reprompt_active;
} RbResolverAwaiting;

typedef struct RbResolverSelection {
    RbI16Vec cards;
    RbStrVec chosen_names;
    RbI16Vec moved_cards;
    RbI16Vec changed_state_members;
    int     area;
    char    area_name[16];
    int8_t  has_area;
    const AbilityEffect *area_step;
    RbI16Vec reveal_picked;
} RbResolverSelection;

typedef struct RbResolverCarried {
    /* Rust Carried.last_offered_sig (resolver.rs:322): dedup signature of the
       last choice_offered log entry, owned by the resolver's lifetime. */
    char    last_offered_sig[RB_CHOICE_SIG_MAX];
    int8_t  has_last_offered_sig;
    int8_t  last_move_moved_any; /* -1 none, 0 false, 1 true */
    int     last_action_result;
    /* Player's numeric pick recorded for the resumed node (was
       RbAbilityQueue.choice_result shared scratch), and the boundary-snapshot
       request flag raised by store_pending_choice (was queue.snapshot_requested). */
    int     choice_result;
    int     snapshot_requested;
    RbFormationSlot formation_plan[RB_STAGE_SIZE];
    int16_t same_unit_paid;
    int16_t n_formation_plan;
    RbI16Vec order_cards;
    int8_t  order_player;
    int8_t  order_actor;
    int8_t  order_to_bottom;
    int     looked_at_origin;
    int     looked_at_deck_position;
    /* Rust AbilityResolver::carried (resolver.rs:371-372): combined-pool
       activation budget for target="both" activate steps. One choice of one
       member across both stages: the self half's skippable prompt sets
       pending_self; picking spends the budget and skips the opponent half,
       while skipping leaves it free for the opponent half. */
    int8_t  both_activation_pending_self;
    int8_t  both_activation_spent;
} RbResolverCarried;

typedef struct RbResolverLook {
    char filter_group[32];
    int filter_heart;
    int look_owner;
    AbilityEffect *after_look;
} RbResolverLook;

typedef struct RbResolverMove {
    char destination[32];
    char state[16];
    int order_any;
    int allow_occupied;
} RbResolverMove;

typedef struct RbResolverDraw {
    int count;
    int target;
    char source[32];
    char dest[32];
    char ctype[32];
    int self_id;
} RbResolverDraw;

/* P2 step 6: ONE owner for decoded ability trees that parked continuations
   point into. Rust's resolver owns its ability/Arc effect nodes for the whole
   resolution; the C previously used GameState-level keepalive slots whose
   pointers had to be tracked in rb_game_destroy's alias containment pass.
   Moving the trees onto the resolver gives every resolution a single
   serializable owner with reset/free/move lifecycle. Heap copies derived from
   those trees (step copies, parked continuations) are owned by
   GameState.effect_arena (P2 step 7). */
typedef struct RbResolverTrees {
    Ability        activation;
    int            activation_valid;
    AbilityEffect *activation_act;  /* wrapper: child[0]=cost, child[1]=effect */
    Ability        cont;            /* post-cost effect-arm decode */
    int            cont_valid;
    /* P2 step 8: the current entry's cost/effect decode (backs rb_entry_cost /
       rb_entry_effect / rb_entry_destination). One cached decode per
       resolution, keyed by (entry_cid, entry_aidx), owned for the resolver's
       lifetime instead of the old GameState-wide keep-alive ring. */
    Ability        entry;
    int            entry_valid;
    int            entry_cid;
    int            entry_aidx;
} RbResolverTrees;

typedef struct RbResolverState {
    RbResolverOwner   owner;
    RbResolverSession session;
    RbResolverInFlight in_flight;
    RbResolverAwaiting awaiting;
    RbResolverSelection selection;
    RbResolverCarried  carried;
    RbResolverLook     look;
    RbResolverDraw     draw;
    RbResolverMove     move;
    RbResolverTrees    trees;
} RbResolverState;

void rb_resolver_state_reset(RbResolverState *r);
void rb_resolver_state_free(RbResolverState *r);
/* MOVE: releases any owned storage in dst, transfers src into dst and leaves
   src zeroed with its default sentinels (never shares an allocation). */
void rb_resolver_state_move(RbResolverState *dst, RbResolverState *src);
/* Detached debut-tree retirement owned by GameState.detached_trees (engine.c
   rb_play_member_ex): track a detached cost/effect root, enumerate the pool
   for rb_game_destroy's alias-containment pass, and release the vector. */
void rb_detached_trees_track(struct GameState *g, AbilityEffect *e);
const AbilityEffect *const *rb_detached_trees_data(const struct GameState *g, int *out_n);
void rb_detached_trees_clear(struct GameState *g);
/* GameState.selected_cards working-pool ownership (grows on demand, loud
   [ALLOC_FAIL] on OOM, free releases and zeroes). */
void rb_selected_cards_reserve(struct GameState *g, int need);
void rb_selected_cards_free(struct GameState *g);
/* Move the unqueued inline_resolver into a newly pushed queue entry (Rust
   Option::take); callers use rb_cur_resolver(g), never two live copies. */
void rb_resolver_handoff_to_entry(struct GameState *g, int entry_idx);
/* ONE accessor: active queue entry's resolver, or g->inline_resolver for
   non-queued host API entry points (never two independent live copies). */
RbResolverState *rb_cur_resolver(struct GameState *g);
void rb_resolver_record_deck_chosen_names(struct GameState *g, const RbChoice *pd,
                                          const int *prompt_ords, const int *mapped_pos,
                                          int n_picks, int sel_before);
void rb_resolver_clear_chosen_names(struct GameState *g);
/* R3f: ONE per-resolution moved-card carrier (Rust Selection.moved_cards,
   resolver.rs:235 / move/mod.rs:914). All readers/writers go through these
   helpers so the list lives on RbResolverState instead of GameState. */
int                rb_resolver_moved_count(const struct GameState *g);
const int16_t     *rb_resolver_moved_cards(const struct GameState *g, int *n);
void               rb_resolver_moved_push(struct GameState *g, int cid);
void               rb_resolver_moved_assign(struct GameState *g, const int *ids, int n);
void               rb_resolver_moved_clear(struct GameState *g);
/* Per-entry look/select filter + after-look continuation (Rust resolver
   awaiting/selection state). Moved off the shared queue scratch. */
int                rb_resolver_look_owner(const struct GameState *g);
void               rb_resolver_set_look_owner(struct GameState *g, int owner);
AbilityEffect     *rb_resolver_after_look(const struct GameState *g);
void               rb_resolver_set_after_look(struct GameState *g, AbilityEffect *e);
const char        *rb_resolver_filter_group(const struct GameState *g);
void               rb_resolver_set_filter_group(struct GameState *g, const char *group);
int                rb_resolver_filter_heart(const struct GameState *g);
void               rb_resolver_set_filter_heart(struct GameState *g, int heart);
void               rb_resolver_look_reset(struct GameState *g);
/* Optional-draw gate continuation (moved off shared queue scratch). */
int                rb_resolver_draw_count(const struct GameState *g);
void               rb_resolver_set_draw_count(struct GameState *g, int count);
int                rb_resolver_draw_target(const struct GameState *g);
void               rb_resolver_set_draw_target(struct GameState *g, int target);
const char        *rb_resolver_draw_source(const struct GameState *g);
void               rb_resolver_set_draw_source(struct GameState *g, const char *source);
const char        *rb_resolver_draw_dest(const struct GameState *g);
void               rb_resolver_set_draw_dest(struct GameState *g, const char *dest);
const char        *rb_resolver_draw_ctype(const struct GameState *g);
void               rb_resolver_set_draw_ctype(struct GameState *g, const char *ctype);
int                rb_resolver_draw_self_id(const struct GameState *g);
void               rb_resolver_set_draw_self_id(struct GameState *g, int self_id);
/* Move-selection continuation (destination/state_change/order flags). */
const char        *rb_resolver_move_destination(const struct GameState *g);
void               rb_resolver_set_move_destination(struct GameState *g, const char *dest);
const char        *rb_resolver_move_state(const struct GameState *g);
void               rb_resolver_set_move_state(struct GameState *g, const char *state);
int                rb_resolver_move_order_any(const struct GameState *g);
void               rb_resolver_set_move_order_any(struct GameState *g, int v);
int                rb_resolver_move_allow_occupied(const struct GameState *g);
void               rb_resolver_set_move_allow_occupied(struct GameState *g, int v);
void               rb_resolver_move_reset(struct GameState *g);
int                rb_resolver_is_select(const struct GameState *g);
void               rb_resolver_set_is_select(struct GameState *g, int v);
int                rb_resolver_active(const struct GameState *g);
void               rb_resolver_set_active(struct GameState *g, int v);
int                rb_resolver_actor(const struct GameState *g);
void               rb_resolver_set_actor(struct GameState *g, int actor);
AbilityEffect     *rb_resolver_resume_eff(const struct GameState *g);
void               rb_resolver_set_resume_eff(struct GameState *g, AbilityEffect *eff);
AbilityEffect     *rb_resolver_deferred_eff(const struct GameState *g);
void               rb_resolver_set_deferred_eff(struct GameState *g, AbilityEffect *eff);
AbilityEffect     *rb_resolver_target_selection_eff(const struct GameState *g);
void               rb_resolver_set_target_selection_eff(struct GameState *g, AbilityEffect *eff);
int                rb_resolver_last_action_result(const struct GameState *g);
void               rb_resolver_set_last_action_result(struct GameState *g, int v);
int                rb_resolver_choice_result(const struct GameState *g);
void               rb_resolver_set_choice_result(struct GameState *g, int v);
int                rb_resolver_snapshot_requested(const struct GameState *g);
void               rb_resolver_set_snapshot_requested(struct GameState *g, int v);
int                rb_resolver_resume_host(const struct GameState *g);
void               rb_resolver_set_resume_host(struct GameState *g, int host);
/* P2 step 9: ConditionalChoice::Effects option list + per-card reprompt flag,
   owned by the current resolution's resolver (RbResolverAwaiting). The const
   accessors are side-effect free (safe from host/report code); the mutating
   helpers operate on the current resolver (rb_cur_resolver). */
int                rb_resolver_choice_options_count(const struct GameState *g);
const AbilityEffect *rb_resolver_choice_option(const struct GameState *g, int idx);
AbilityEffect     *rb_resolver_choice_option_mut(struct GameState *g, int idx);
/* Deep-clone e->options[0..n_options) into the awaiting option list (clearing
   any previous list first); returns the number of options cloned. */
int                rb_resolver_choice_options_build(struct GameState *g,
                                                    const AbilityEffect *e);
/* Free every option and reset count + reprompt flag. */
void               rb_resolver_choice_options_clear(struct GameState *g);
/* Shift the list left past idx (no free: the caller keeps the detached option). */
void               rb_resolver_choice_options_remove(struct GameState *g, int idx);
int                rb_resolver_choice_reprompt_pending(const struct GameState *g);
void               rb_resolver_set_choice_reprompt_pending(struct GameState *g, int v);
/* Owned decoded-ability trees (P2 step 6). publish_* takes a struct copy of
   the caller's decoded Ability; the caller must zero its local copy before
   rb_free_ability so there is exactly one owner. clear_* frees immediately. */
int                rb_resolver_activation_valid(const struct GameState *g);
Ability           *rb_resolver_activation(const struct GameState *g);
void               rb_resolver_publish_activation(struct GameState *g, const Ability *ab);
void               rb_resolver_clear_activation(struct GameState *g);
AbilityEffect     *rb_resolver_activation_act(const struct GameState *g);
void               rb_resolver_set_activation_act(struct GameState *g, AbilityEffect *act);
int                rb_resolver_cont_valid(const struct GameState *g);
Ability           *rb_resolver_cont(const struct GameState *g);
void               rb_resolver_publish_cont(struct GameState *g, const Ability *ab);
void               rb_resolver_clear_cont(struct GameState *g);

typedef struct {
    /* int16_t: card ids are < RB_MAX_CARD_IDS (4096), costs/enums/indices are
       small. Same exactness argument as RbBag; measured queue occupancy is
       reported in [MEM_PEAK_QUEUE] (2026-12-23 audit). */
    int16_t card_id;
    int16_t ability_idx;
    int16_t cost_paid;
    /* Rust AbilityQueueEntry.cost_waived (queue.rs:99): 「コストを支払わずに
       発動させる」 marks the entry waived without paying, leaving cost_paid
       false so conditional_on (Q343) still sees "no cost was paid". */
    int16_t cost_waived;
    int16_t cost;  /* ability cost for pay_cost_all_discard etc. */
    int16_t effect_started;
    int16_t completed;
    int16_t optional_cost_result;
    int16_t cost_paid_index;
    int16_t choice_card_no;
    /* Rust's `entry.choice_card_no` is `Option<ChoiceRoute>`, and ChoiceRoute has a
       `Raw(String)` variant (types.rs:55-62) used for dynamic routes — e.g. a
       position_change route that carries the opponent target. An int tag cannot
       represent that string, so the raw text is kept here alongside the tag.
       queue.rs:340-345 matches `is_route_opponent` on this prefix:
           "position_change:opponent:"
       `has_choice_route_raw` distinguishes "no Raw route" from "empty Raw route". */
    char choice_route_raw[64];
    int16_t has_choice_route_raw;
    /* owned pending-action list (mirrors Rust entry.pending_actions):
       UNEXECUTED deep-cloned AbilityEffect values parked on a sequential pause,
       consumed ONLY by rb_queue_resume_pending_actions (choice/mod.rs:125).
       TOMBSTONE (2026-12-26 single-runner convergence): `pending_actions_ran`
       deleted — parked clones ARE the continuation now, never mirror copies of
       a parallel tree walk, so an anti-double-run flag is meaningless. */
    /* Item #4: dynamic owned Vec<AbilityEffect> (Rust entry.pending_actions);
       no fixed RB_ENTRY_PENDING_CAP truncation. */
    AbilityEffect **pending_actions;
    int16_t pending_actions_n;
    int16_t pending_actions_cap;
    int16_t has_pending_choice;
    /* TOMBSTONE (2026-12-23 RAM audit): `RbChoice pending_choice` (Rust's
       entry.pending_choice) lived here and was 0W/0R in the C tree — the only
       parked choice is `RbAbilityQueue.pending` + `has_pending`, and no site
       ever read or wrote this copy (tree-wide grep for `.pending_choice` /
       `->pending_choice`). 12 x 3 632 B = 43 584 B removed from GameState.
       Do NOT re-add a parked RbChoice here without first proving a second
       concurrent prompt needs it; `RbChoice` itself belongs on the queue. */
    char spawn_target[64];     /* resolver spawn_context.target for this entry */
    int16_t has_resolver;      /* persistent resolver is attached to this entry */
    int16_t triggering_member_id;
    int16_t use_limit_recorded;
    int16_t optional_moves_all_moved; /* 0=None(unset), 1=Some(true), 2=Some(false)
                                      -- mirrors Rust Option<bool> while keeping
                                      memset's 0 as the DEFAULT "unset";
                                      see draw.c draw_blocked_by_incomplete_placement */
    /* The C's carrier for `in_flight.deferred_conditional_gate`'s DISARM.
       Rust consumes the そうした場合 gate on the FIRST answer of the armed
       step, whatever that answer was (choice/mod.rs:380-388 sets the flag
       false before testing `indices.is_empty()`), so a later empty answer to
       the same step's any-number re-prompt must NOT drop the tail. The C
       re-derives the arm from the prompt + parked parent on every answer
       (RbAbilityResolver is memset per entry point), so without this persisted
       bit the re-prompt's skip looked like a first-answer decline and dropped
       the reward (parity_under_member awakening_move_1_of_2). */
    int16_t deferred_gate_consumed;
    char trigger[32];
    /* Owned dynamic card-id list (Rust entry.trigger_moved_cards Vec<i16>). */
    RbI16Vec trigger_moved_cards;
    /* Rust: condition_cache: SmallVec<[(Condition, bool); 2]> with structural
       PartialEq equality and `retain` + `push` (replace-and-move-to-end).
       C stores borrowed pointers to decoded conditions (they live in the card
       DB for the whole game); text-keyed callers carry cond == NULL + text.
       NO pointer-hash key: equality is rb_condition_equal / strcmp on text.
       Dynamically grown list (no fixed cap/eviction), owned by the entry. */
    RbCondCacheEntry *cond_cache;
    int               cond_cache_n;
    int               cond_cache_cap;
    char player_id[16];
    char choice_player_id[16];
    /* Resolver-owned Selection, part 1: the per-entry `selection.cards`
       (all_selected). The C kept ONE global pool on GameState, so a
       continuation running after a nested drain wrote its pick into the next
       entry's pool (parity_sequential T1: change_state's 572 was moved to the
       deck by ab#1). Loaded/stored by rb_selection_enter. APPENDED. */
    RbI16Vec sel_cards; /* hand/stage slot indices < 512: exact */
    /* R3f: ONE inline resolver per queue entry, no heap pointer or lazy alloc.
       Grouped by lifetime exactly like Rust's `resolver: Box<AbilityResolver>`
       on AbilityQueueEntry (turn/actions/mod.rs:1884). */
    RbResolverState resolver;
    /* Rust `AbilityQueueEntry.conditional_choice: Option<ConditionalChoice>`'s
       EFFECT variant (position.rs:234-236 parks the conditional_on_optional
       tree on the entry before the pay/skip gate; the answer reads it back at
       :700-719 as `cond_choice.or(entry_eff)`). The C's string latch
       (RbRulesState.conditional_choice) can only carry the Str variant, and
       rb_entry_effect() cannot answer on the inline path -- there is no entry
       at all, and the minted dummy entry has card_id -1 -- so the gate was
       answered and its branch dropped (parity_bp7
       kanon_select_three_any_order_and_draws_nothing). Owned deep clone,
       freed by entry_clear_pending_actions. APPENDED. */
    AbilityEffect *conditional_choice_effect;
    /* Rust Impl-at-queue.rs:143 `trigger_appeared_cards: SmallVec<[i16; 4]>` --
       the APPEARANCE twin of trigger_moved_cards above, snapshotted at enqueue
       time (trigger.rs:287 `trigger_appeared_cards: self.recently_appeared_cards
       .clone()`). The effect-time condition re-check can run after the live
       appearance batch was consumed, so a self-referential 「このメンバーが登場」
       condition needs this snapshot to still see its own event (appearance.rs:
       81-96 `appeared_in_current_batch`). APPENDED. */
    RbI16Vec trigger_appeared_cards;
    /* 1 when this entry was enqueued by the generic 自動 scan even though its
       event condition evaluated FALSE at enqueue time. Rust never sees such
       entries: its watch_mask / needs_dispatch_prefilter (card/watch.rs,
       event_bus.rs:443-472) drops them at the scan. The C keeps the entry (the
       coarse scan has no watch mask and the enqueue-time evaluation is not
       faithful for every variant -- see queue_zone_abilities' prefilter note),
       but it is not a real standby ability for the Rule 9.5.3.2 ordering
       prompt: counting it raised SelectAutoAbility where Rust has none
       (measured: energy_placed_by_own_effect_gain_blade_test). APPENDED. */
    int16_t cond_failed_at_enqueue;
    /* 1 when this entry was minted by queue_mint_dummy_entry (ability_queue.c)
       as the C's stand-in for Rust's current entry on an inline activation.
       Rust's dummy has an empty player_id (queue.rs:370-371), so it never
       matches available_for; the C stamps the ability master's player_id on it
       for routing, which made it look like a real standby ability to the
       Rule 9.5.3.2 ordering prompt. An explicit mint flag -- NOT card_id < 0,
       which also describes legitimate Rust `card_id: None` standby entries
       (test_rule_9_5_3.c) -- is how the two are told apart. APPENDED. */
    int16_t is_dummy;
    /* R3f-2: Rust `entry_trigger_moved_cards() -> Option<&[i16]>` can be
       Some(&[]) (a recorded EMPTY trigger batch), which is terminal for
       preceding_moved_pool_evidence (A8/D105). n_trigger_moved_cards == 0
       alone cannot distinguish Some(empty) from None. APPENDED. */
    uint8_t has_trigger_moved_snapshot;
} RbQueueEntry;

/* ── TriggerEvent (engine/src/ability/types.rs::TriggerEvent) ────────── */
#define RB_TE_MAX_MOVED        16
#define RB_TE_MAX_APPEARED     16
#define RB_TE_ZONE_SZ          32
#define RB_TE_PLAYER_SZ        16
typedef struct {
    int   moved_cards[RB_TE_MAX_MOVED];
    int   n_moved_cards;
    char  moved_from_zone[RB_TE_ZONE_SZ];
    int   has_moved_from_zone;
    int   position_change_occurred;
    struct { int card_id; char source_zone[RB_TE_ZONE_SZ]; } appeared_cards[RB_TE_MAX_APPEARED];
    int   n_appeared_cards;
    int   energy_placed_by_effect;
    char  energy_placed_by_player[RB_TE_PLAYER_SZ];
    int   has_energy_placed_by_player;
} RbTriggerEvent;

/* ── EffectSpawnContext (engine/src/ability/types.rs::EffectSpawnContext) */
#define RB_ESC_SZ 64
typedef struct {
    char target[RB_ESC_SZ];
    char destination[RB_ESC_SZ];
    char source[RB_ESC_SZ];
    int  position;
} RbEffectSpawnContext;

/* ── StepOutput (engine/src/ability/types.rs::StepOutput) ───────────── */
#define RB_SO_MAX_CARDS 128
typedef struct {
    int  cards[RB_SO_MAX_CARDS];
    int  n_cards;
    int  has_value;
    int  value;
    int  has_accepted;
    int  accepted;
} RbStepOutput;

/* ── ValueRef (engine/src/ability/types.rs::ValueRef) ───────────────── */
typedef enum {
    RB_VR_LITERAL       = 0,
    RB_VR_STEP_VALUE    = 1,
    RB_VR_STEP_ACCEPTED = 2,
    RB_VR_STEP_OFFSET   = 3
} RbValueRefKind;
typedef struct {
    RbValueRefKind kind;
    int            literal_value;
    char           step_id[64];
    int            offset;
} RbValueRef;

/* ── ZoneSnapshot (engine/src/ability/types.rs::ZoneSnapshot) ────────── */
typedef struct {
    int hand_count;
    int stage_count;
    int waitroom_count;
    int energy_count;
    int active_energy_count;
    int deck_count;
} RbZoneSnapshot;

/* ── AbilityTraceNode (engine/src/ability/types.rs::AbilityTraceNode) ── */
#define RB_TRACE_MAX_CHILDREN 64
typedef struct RbAbilityTraceNode RbAbilityTraceNode;
struct RbAbilityTraceNode {
    char label[128];
    char card[64];
    int  has_card;
    RbZoneSnapshot before;
    int  has_before;
    RbZoneSnapshot after;
    int  has_after;
    RbAbilityTraceNode *children[RB_TRACE_MAX_CHILDREN];
    int  n_children;
};

/* ── EffectPipeline (engine/src/ability/types.rs::EffectPipeline) ────── */
typedef struct { RbAbilityTraceNode *trace; } RbEffectPipeline;

/* R7 tombstone: `RbStepState` / `RbStepResultEntry` / `rb_step_state_*`
   (~155 KB struct, 0 callers in C and write-only/dead in Rust) DELETED. */

/* ── Full Choice enum (RbFullChoice mirrors engine/src/ability/types.rs::Choice) ── */
#define RB_MAX_CC_STRINGS   32
#define RB_MAX_CC_U8S       64
#define RB_MAX_CC_CARDS     64
typedef enum {
    RB_CC_SELECT_CARD        = 0,
    RB_CC_SELECT_TARGET      = 1,
    RB_CC_SELECT_POSITION    = 2,
    RB_CC_SELECT_HEART_COLOR = 3,
    RB_CC_SELECT_HEART_TYPE  = 4,
    RB_CC_SELECT_AUTO_ABILITY= 5,
    RB_CC_SELECT_LIVE_SUCCESS= 6
} RbFullChoiceKind;
typedef struct { uint8_t values[RB_MAX_CC_U8S]; int n_values; } RbFullChoiceU8Vec;
typedef struct { char strings[RB_MAX_CC_STRINGS][64]; int n_strings; } RbFullChoiceStringVec;
typedef struct RbFullChoice {
    RbFullChoiceKind kind;
    char zone[32]; char card_type[32]; int has_card_type; int count;
    char description[RB_CHOICE_DESC_MAX]; char description_en[RB_CHOICE_DESC_MAX]; char description_ja[RB_CHOICE_DESC_JA_MAX];
    int  allow_skip; int cost_limit; char cost_limit_op[8]; int has_cost_limit;
    int  cost_total; char cost_total_op[8]; int has_cost_total;
    RbFullChoiceU8Vec cost_values; char group[32];
    RbFullChoiceStringVec characters; int has_characters;
    RbFullChoiceStringVec heart_colors; int require_all_heart_colors;
    RbFullChoiceStringVec name_fragments; char target_player_id[16];
    int  blind; int is_reveal; char picker[32]; char destination[32];
    int  discard_remaining; int is_select_action;
    int  filtered_indices[RB_MAX_ZONE]; int n_filtered; int has_filtered;
    char target[64]; RbFullChoiceStringVec options; char position[32];
    RbFullChoiceStringVec hc_options;
    RbFullChoiceStringVec aa_options; RbFullChoiceStringVec ls_options;
} RbFullChoice;

/* ── ChoiceResult (engine/src/ability/types.rs::ChoiceResult) ───────── */
typedef struct {
    RbChoiceResultKind kind;
    int   card_indices[RB_MAX_CC_CARDS]; int n_card_indices;
    char  target[64]; char position[32];
    char  heart_colors[RB_MAX_CC_STRINGS][24]; int n_heart_colors;
    char  heart_types[RB_MAX_CC_STRINGS][24];  int n_heart_types;
    int   auto_ability_queue_index; int live_success_card_index;
} RbChoiceResult;

/* ── LookAndSelectStep (engine/src/ability/types.rs::LookAndSelectStep) ── */
typedef struct {
    RbLookAndSelectStepKind kind;
    int  look_count; char look_source[32];
    int  select_count; int select_max_per_group; int has_select_max_per_group;
    char finalize_destination[32]; char finalize_source_zone[32];
} RbLookAndSelectStep;

/* ── ChoiceBuilder (engine/src/ability/types.rs::ChoiceBuilder) ──────── */
typedef struct RbChoiceBuilder {
    RbFullChoice ch;
} RbChoiceBuilder;

/* Turn-limited ability use ledger (Rust HashMap keyed by
   (card_id, ability_index) and turn): owned dynamic parallel vectors, no cap. */
typedef struct {
    RbChoice pending;
    int      has_pending;      /* 1 if choice is waiting for player input */
    /* snapshot_requested moved into RbResolverState.carried
       (rb_resolver_snapshot_requested / rb_resolver_set_snapshot_requested). */
    int      actor;            /* player who must answer (0/1) */
    /* deferred effect continuation moved into RbResolverState.in_flight
       (rb_resolver_deferred_eff / rb_resolver_set_deferred_eff). */
    RbQueueEntry entries[RB_QUEUE_DEPTH];
    int      n_entries;
    int      cur;              /* index of current entry being resolved */
    int      *use_keys;
    int      *use_counts;
    int      n_uses;
    int      cap_uses;
    int      use_turn;         /* turn number for which use_keys are valid */
    RbQueueState state;        /* QueueState FSM (Idle/Resolving/AwaitingChoice/Draining) */
    /* choice-resume continuation: when an effect node emits a choice it stores
       itself here so rb_resume_with_choice can re-enter handle_action for that
       node (applying the selection) instead of re-traversing its children. */
    /* resume_eff / resume_host moved into RbResolverState.in_flight
       (per-entry ownership) from these shared queue scratch fields. */
    /* resume_actor moved into RbResolverState.session.actor (per-entry). */
    /* DEDICATED slot for the success-zone replacement card (added 2026-10-05
       as a queue field) MOVED to GameState.pending_success_replacement_card_id:
       it mirrors a Rust GameState field, not queue scratch. */
    /* resume_is_select / resume_active moved into RbResolverState.session
       (per-entry ownership) from these shared queue scratch fields. */
    int      auto_ability;     /* 1 if pending choice is an auto-ability (drainable) */
    /* The continuation route lives on RbChoice.resume_route (pending choice
       ownership); no resolver/queue scratch mode remains. */
    /* choice_result moved into RbResolverState.carried
       (rb_resolver_choice_result / rb_resolver_set_choice_result). */
    /* R3e: select/active continuation flags live on
       RbResolverState.session (see rb_resolver_is_select/active). */
    /* selection filter snapshot (mirrors SelectionContext group/heart filter) —
        copied from the pending choice before it is cleared so rb_look_resume can
        validate the kept card. Empty/negative = no filter. */
    /* R3e moved the look/select filter + after-look continuation into
       RbResolverState.look (per-entry resolver ownership); these four shared
       queue scratch fields are gone. */
    /* TOMBSTONE (2026-12-26 single-runner convergence): raw AST pointer
       continuation `resume_parent` / `resume_child` DELETED. Sequential and
       wrapper tails park as owned values in entry.pending_actions and resume
       through rb_queue_resume_pending_actions alone. */
    /* heart-color choice result (mirrors Rust execute_choice → conditional_choice =
        Str(color) consumed by execute_gain_resource). Set when a select/choice with a
        heart_color extra is answered; the following gain_resource reads it. -1 = none. */
    int      selected_heart_color;
    /* target_selection_eff moved into RbResolverState.in_flight
       (rb_resolver_target_selection_eff / rb_resolver_set_target_selection_eff). */
    /* optional-draw gate resume (mirror draw.rs:execute_draw_wrapper +
        emit_pay_skip_gate). On resume we perform the draw directly instead of
        re-executing the effect (which would re-emit the gate → infinite loop). */
    /* Optional-draw gate continuation moved into RbResolverState.draw
       (per-entry ownership) from these shared queue scratch fields. */
    /* (dead `just_completed_ability_key` copy DELETED: the live field is
       GameState.just_completed_ability_key; this one had 0 readers.) */
    /* pending_repeat_actions moved into RbResolverState.awaiting
       (P2 step 5; Rust AbilityResolver.pending_repeat_actions). */
    /* TOMBSTONE 2026-12-23 (RAM audit): `has_pending_reprompt_choice` and
       `RbChoice pending_reprompt_choice` are DELETED (3 644 B). The only code
       that ever named them was rb_queue_init's explicit zeroing
       (ability_queue.c), immediately followed by `memset(q, 0, sizeof(*q))` --
       so they had 0 writers and 0 readers by construction. The reprompt state
       that IS live is RbSelectionContext's own
       `has_pending_reprompt_choice` / `pending_reprompt_choice[16]`
       (src/ability/choice.c), a different struct. */
    /* choice_options / choice_options_n / choice_options_cap /
       choice_reprompt_pending moved into RbResolverState.awaiting (P2 step 9):
       the option effects belong to the resolution that raised the prompt. */
    /* Move-selection continuation moved into RbResolverState.move
       (per-entry ownership) from these shared queue scratch fields. */
    /* R3d tombstone: `cancel_remaining_commands` moved to
       RbResolverState.in_flight.cancel_remaining_commands. */
    /* Rust resolver.carried.last_action_result: the (action, succeeded) pair a
       leaf effect publishes for the following `action_success_condition`
       (「これにより無効にした場合」). Encoded 0 = unset, 1 = the referenced
       action succeeded, 2 = it failed. Only invalidate_ability carries such a
       condition in the corpus (2 nodes), so a single tri-state is enough.
       Placed here -- in what is otherwise alignment padding before the pointer
       array below -- so this APPEND does not move the pinned sizeof(GameState)
       that harness_self A4 guards. */
    /* last_action_result moved into RbResolverState.carried
       (rb_resolver_last_action_result / rb_resolver_set_last_action_result). */
    /* pending_deferred_costs moved into RbResolverState.awaiting
       (P2 step 5; Rust AbilityResolver.pending_deferred_costs). */
    /* (resume_move_order_any / resume_move_allow_occupied moved into
       RbResolverState.move; the fields below this comment are unrelated.) */
    /* Fallback for Rust's per-entry `optional_cost_result` when the resolution
       has NO queue entry (the inline activation path). 0 = unset, 1 = paid,
       2 = declined (memset leaves 0, so the sentinel must not be 0). Written by
       the pay/skip answer arms and read once by conditional_on_optional, which
       otherwise sees result = None and emits a prompt instead of the branch
       (parity_target_player e2/e3/e5). APPENDED. */
    int last_optional_cost_result;
    /* Resolver-owned Selection, part 2: which entry's selection is currently
       loaded into g->selected_cards, and which entry owns the open prompt.
       APPENDED. */
    int sel_owner;      /* entry index, or -1 */
    int choice_entry;   /* entry that raised the pending choice, or -1 */
    /* Nested pointer-stack `resume_outer_parent`/`resume_outer_child`/
       `n_resume_outer`/`resume_parent_tail_owned` DELETED 2026-12-26 (flat
       `entry.pending_actions` values give [inner..., outer...] order with no
       stack).        `paused_cmd_keep` holds only interrupted pending_actions
       clones whose subtree a live prompt's resume_eff still references, so
       freeing the local batch cannot dangle them. Moved into
       RbResolverState.awaiting (P2 step 5), freed on prompt close and with
       the owning resolver. */
} RbAbilityQueue;

/* rb_queue_push_with_trigger and rb_queue_save_pending_actions: DECLARATIONS
 * REMOVED 2026-10-05.
 *
 * Both DEFINITIONS were already gone -- ability_queue.c:322 and :363 carry full
 * TOMBSTONEs for them dated 2026-10-05 -- and both prototypes survived here. The
 * first tombstone says so in as many words ("removing it would mean editing a
 * header this change does not own"), which is exactly the trap this header is in:
 * a prototype that outlives its definition is a documented API that is a LINK
 * ERROR. `bash tools/zz_proto.py` reported both by name.
 *
 * The tombstones' Rust arguments stand, and they are worth keeping next to the
 * declarations they refer to:
 *   - push_with_trigger: no Rust free function has this shape. Every Rust
 *     enqueue goes through trigger_auto_ability (core/game_state/abilities.rs:
 *     1239-1293) into enqueue_printed_ability (:1282-1326) or
 *     enqueue_gained_ability (:1331-1376), and BOTH take `player_id: String` and
 *     BOTH write it. "Push an entry and stamp a trigger on it" is not a
 *     capability Rust left behind.
 *   - save_pending_actions: its Rust twin IS live
 *     (queue.rs:544, called from compound/conditional_on.rs:43) and the C site is
 *     live too (compound.c:693-699, rb_compound_conditional_on_result), but the C
 *     counterpart there is rb_queue_extend_pending_actions, Rust's
 *     `pending_actions.extend(actions)` at queue.rs:546. The count-only signature
 *     cannot name WHICH effects to append, so no site needs it. */
void rb_queue_set_entry_trigger(struct GameState *g, int entry_index, const char *trigger,
                                const int *moved_cards, int n_moved);
void rb_queue_clear(RbAbilityQueue *q);
/* Releases every owned resource of one queue entry and zeroes it (safe on a
   zeroed entry; idempotent after release). */
void rb_queue_entry_release(RbQueueEntry *e);
/* MOVE: releases dst, transfers src into dst and leaves src zeroed. */
void rb_queue_entry_move(RbQueueEntry *dst, RbQueueEntry *src);
int  rb_queue_has_pending(const RbAbilityQueue *q);
RbQueueState rb_queue_state(const RbAbilityQueue *q);
void rb_queue_set_state(RbAbilityQueue *q, RbQueueState s);
int rb_use_limit_reached(RbAbilityQueue *q, int card_id, int ability_idx, int limit, int cur_turn);
int rb_queue_use_push(RbAbilityQueue *q, int key, int count);
void rb_queue_uses_free(RbAbilityQueue *q);
void rb_record_use(RbAbilityQueue *q, int card_id, int ability_idx, int cur_turn);
int rb_use_count(RbAbilityQueue *q, int card_id, int ability_idx, int cur_turn);
void rb_choice_set_route(RbChoice *ch, RbChoiceRoute r);
void rb_choice_set_description(RbChoice *ch, const char *desc);

/* One flattened (card_id, colour, entry) triple of Rust's
 * PerformanceSnapshot.performance_need_heart_modifiers. */
typedef struct { int16_t card_id; int8_t color; RbModifierEntry entry; } RbPerfNeedHeartMod;

/* First-occurrence union of every (card_id, colour) need-heart triple captured
   at a live window. Rust's restore_performance_need_heart_modifiers dedupes
   exactly this way over its unbounded performance_snapshots Vec
   (modifiers.rs:2161-2174, `restored.insert((cid, color))`), so storing the
   union once is behaviourally the same as replaying all snapshots -- and it
   does not lose entries when the snapshot history is long. Owned dynamic
   vector (the old fixed 128-entry array could drop entries). */
typedef struct {
    RbPerfNeedHeartMod *e;
    int n;
    int cap;
} RbPerfNeedHeartUnion;
int rb_perf_need_heart_union_add(struct GameState *g, int card_id, int color,
                                RbModifierEntry entry);
void rb_perf_need_heart_union_free(struct GameState *g);

/* MemberContribution (engine/src/core/types.rs:515-531), populated at
 * live.rs:1891-1908. It is the struct that makes rb_effective_blade_parts,
 * rb_member_heart_detail and rb_need_satisfied in core/stats_pipeline.c
 * REACHABLE: their only Rust callers are build_member_contributions
 * (live.rs:1871, :1882), which returns a Vec<MemberContribution>.
 * base_notes/bonus_notes/transform_delta are hard-zero at construction and only
 * filled later at live.rs:3035. ability_heart_bonuses / ability_blade_bonuses are
 * deliberately NOT reproduced - wire them once AbilityBonus's shape is confirmed.
 *
 * MOVED HERE 2026-10-02: this is a member of RbLiveSnapshot, and C requires the
 * complete type before the enclosing struct. It previously lived ~1170 lines
 * below, which is why RbLiveSnapshot could not carry it and live.c parked the
 * data in a file-static — removed in R4c-live in favour of a call-scoped
 * vector on rb_perform_live's stack. */
/* Rule 8.3.11 / 8.3.15: a member's contribution to the performance -- its
   blade total (8.3.11) and its heart icons (8.3.15). */
typedef struct {
    int16_t     source_id;       /* i16 */
    uint8_t     slot;            /* u8::try_from(stage index) */
    uint8_t     base_hearts[8];
    uint8_t     bonus_hearts[8];
    uint8_t     base_blades;     /* effective_blade_parts .0 */
    uint8_t     bonus_blades;    /* effective_blade_parts .1 */
    uint8_t     base_notes;
    uint8_t     bonus_notes;
    uint8_t     draw_icons;      /* HeartColor::Draw entries of card.special_heart */
    const char *card_no;         /* owned by the snapshot */
    uint8_t     is_wait;         /* mods.orientation[cid]==Wait, live.rs:1886-89 */
    uint8_t     transform_delta[8];
    /* CORRECTED 2026-10-02. `spare` / `base_score_total` / `card_bonus_total` were
     * briefly added HERE, which is WRONG: they are not per-member. Rust's shapes are
     *   PerformanceSnapshot.base_score_total : u8      (types.rs:498)
     *   PerformanceSnapshot.card_bonus_total : u8      (types.rs:500)
     *   LiveCardResult.spare                : [u8; 8] (types.rs:512)
     * i.e. the first two are per-SNAPSHOT and the third is per-LIVE-CARD. As members
     * of RbMemberContribution no faithful body could write them, and they would read
     * as covered when they were not. They now live on RbLiveSnapshot as
     * base_score_total / card_bonus_total / live_spare[]. */
} RbMemberContribution;

/* Rule 8.3.15-8.3.17: this snapshot records the performance's heart totals
   (8.3.15), the per-live needed-heart check (2.11 / 8.3.16) and its pass/fail
   outcome (8.3.17). */
typedef struct {
    int8_t   player; /* 0/1 */
    uint8_t  turn;
    uint8_t  total_hearts[8];
    int16_t  lives[RB_MAX_LIVE_CARDS];
    uint8_t  n_lives;
    uint8_t  total_score;
    uint8_t  success; /* 1 if all_pass */
    int16_t  surplus_hearts; /* total_pool - total_required, -1 on fail */
    int16_t  note_icons;
    uint8_t  live_passed[RB_MAX_LIVE_CARDS]; /* per-live verdict (populate_live_verdicts) */
    /* per-live allocation detail (mirror live.rs::populate_live_verdicts:
        lives[i].required / filled / score). Filled by allocate_and_verdict.
        Widths mirror Rust LiveCardResult: required/filled/score are u8. */
    uint8_t  live_required[RB_MAX_LIVE_CARDS][8];
    uint8_t  live_filled[RB_MAX_LIVE_CARDS][8];
    uint8_t  live_score_detail[RB_MAX_LIVE_CARDS];
    int16_t  surplus_per_color[8];
    int16_t  yell_cards[RB_MAX_LIVE_CARDS * 3];
    uint8_t  n_yell_cards;
    int16_t  yell_blade_hearts[8];
    /* ── Verified-missing GameState members (mod.rs; shapes from an audit that
     * checked each against its Rust twin) ──────────────────────────────────
     * ONLY fields with a confirmed Rust counterpart are added here. Two that were
     * requested are deliberately NOT added:
     *   current_turn_phase - Rust has a real field, but RbGscTurnPhase is fully
     *     DERIVABLE from g->phase + g->first_attacker/g->second_attacker, and
     *     rb_gsc_current_turn_phase already derives it. Adding it would create a
     *     second source of truth.
     *   mods.last_cost_energy_count - no Rust field of that name could be found in
     *     game_state/modifiers.rs or game_state/mod.rs. Do not add until someone
     *     confirms the twin exists. */
    /* Rust PerformanceSnapshot.performance_need_heart_modifiers (types.rs:481),
     * captured at phases.rs:324-333 and :621-632, consumed by
     * restore_performance_need_heart_modifiers (game_state/modifiers.rs:2136-2159).
     * The capture is a FLATTENING of the whole map, not a delta:
     *   mods.need_heart_modifiers.iter()
     *     .flat_map(|(&card_id, colors)| colors.iter().map(|(&c, e)| (card_id, c, *e)))
     *     .collect()
     * The C source shape already exists as RbMods.need_heart[RB_MAX_CARD_IDS][8]
     * of RbModifierEntry{int16_t set; int16_t add;} (rabuka.h:198), with
     * rb_mods_add_need_heart / rb_mods_set_need_heart / rb_mods_get_need_heart
     * already exported. Only ever ITERATED, never keyed.
     * NOTE: the whole need_heart_modifiers EFFECT FAMILY is still absent from the
     * C tree - a repo-wide grep finds only the "need_heart_mod" string-table entry
     * and one classification. Nothing writes or reads mods.need_heart yet, so this
     * field is the missing restore SIDE only; the granting side still has to be
     * ported or restoring is a no-op.
     *
     * TOMBSTONE 2026-12-23 (RAM audit, snapshot split): the per-snapshot array
     * and counter are DELETED. The restore dedupes (card_id, colour) across ALL
     * snapshots, so only the first occurrence per pair is ever applied -- a
     * single first-occurrence union (RbPerfNeedHeartUnion on GameState,
     * rb_perf_need_heart_union_add) is behaviourally identical and costs 128
     * entries once instead of 32 entries x 64 snapshots. It also no longer
     * loses history when the snapshot ring wraps. */
    /* TOMBSTONE 2026-10-04 (field census): `base_score_total`, `card_bonus_total`
   and `live_spare[RB_MAX_LIVE_CARDS][8]` are DELETED. All three were 0 writers
   and 0 readers, and the note they carried was RIGHT about Rust and was still
   the wrong reason to keep them: they are WRITE-ONLY IN RUST, so a C producer
   would have had nothing to feed.
     `PerformanceSnapshot.base_score_total` (core/types.rs:498) and
     `.card_bonus_total` (:500) are written once, in `finalize_snapshot_fields`
     (turn/live.rs:771-782), and read NOWHERE in engine/src -- not by the
     condition evaluator, not by the live-success check, not by the display
     projection. The only readers anywhere are the characterisation test
     tests/test_modules/characterization/performance_snapshot_audit_test.rs:82/144.
     `LiveCardResult.spare` (types.rs:512) is written at live.rs:733-741 and
     initialised empty at live.rs:3153; a search of all of engine/src finds the
     identifier `spare` only in those two places and in unrelated bot-local
     variables. Nothing consumes it.
   So all three existed "for the web/JSON surface" (the old comment's words) while
   the web surface in the C reads `live_score_detail` / `surplus_per_color`, which
   are live. The superseded note asked src/turn/live.c for the three bodies "three
   lines each"; those three lines would have written values no consumer in either
   engine can observe, which is precisely the "producer for something nobody
   consumes" defect this census set out to remove. `member_contributions` below is a
   DIFFERENT case and is live -- see its own comment. */
    /* Rust LivePerformanceData.member_contributions (types.rs:515-531), built by
     * build_member_contributions (live.rs:1844-1915) which returns a Vec that
     * .iter_mut().find(|m| m.source_id == app.target_card_id) walks in
     * enrich_from_applications (live.rs:1329). ADDED 2026-10-02: without this
     * field live.c parked the same data in a file-static, so nothing outside
     * live.c could reach it and rb_enrich_from_applications was empty. */
    /* TOMBSTONE 2026-12-23 (RAM audit, snapshot split): `member_contributions`
       and `n_member_contributions` are DELETED from the snapshot ring. Rust
       keeps them per PerformanceSnapshot, but the C has NO consumer of the
       historical copies: the only accesses were live.c's enrich loop, which
       wrote the entry for the snapshot's own seat and then computed
       transform_delta in place. Nothing read the result (grep over src/ and
       tests/). R4c-live removed the per-seat mirror static too: the vector is
       now owned by the single rb_perform_live frame, matching Rust's
       LivePerformanceData.member_contributions lifetime, so the 144 B per
       snapshot (x64 = 9216 B) is no longer paid for history nobody reads. If
       a real consumer appears, give it the per-live buffer, not 64 copies. */
} RbLiveSnapshot;


/* Rule 9.2.1.2: these are the 継続効果 durations -- 8.4.11 expires the live-end
   and turn-end ones; a permanent one lasts "このゲーム中". */
/* A modifier granted by a trigger with a Duration that must be reverted when
   the duration expires. Mirrors engine/src/core/game_state/mod.rs TemporaryEffect.
   dur: 0 = permanent (no expiry), 1 = live_end/during_live (revert at live
   phase end), 2 = until_end_of_turn/first_turn (revert at turn rollover). */
/* Measured peak occupancy over the full gate + soak corpus (2026-12-23,
   [MEM_PEAK] from the queue-drain audit hook): 14. 32 keeps 2x headroom.
   Rust is a Vec (unbounded); every push site checks the cap, so an overflow
   drops a temporary effect -- the headroom is deliberate. Was 64. */
#ifndef RB_MAX_TEMP_EFFECTS
#define RB_MAX_TEMP_EFFECTS 32
#endif
#define RB_TEMP_PERM      0
#define RB_TEMP_LIVE_END  1
#define RB_TEMP_TURN_END  2
#define RB_REVERT_NONE            0
#define RB_REVERT_BLADE_SET       1
#define RB_REVERT_BLADE_TYPE      2
#define RB_REVERT_HEART_MULT      3
#define RB_REVERT_HEART_COPY      4
#define RB_REVERT_COST_SET        5
#define RB_REVERT_TEXT            6
#define RB_REVERT_ORANGE_GRANT    7
/* Q353: unwinds RbMods.recolour shifts and drops the conversion; the generic
   heart subtraction still reverts the one-shot items recorded on the temp. */
#define RB_REVERT_HEART_RECOLOUR  8
#define RB_REVERT_SCORE_SET       9
/* Measured peak 1 over the full gate + soak corpus (2026-12-23 [MEM_PEAK]). */
#define RB_MAX_DELAYED_GAINED 8
typedef struct {
    int card_id;
    AbilityEffect *effect;
} RbDelayedGainedEffect;
typedef struct {
    /* int16_t, not int: card ids are < RB_MAX_CARD_IDS (4096), the resource
       amounts are the same int16 quantities the modifier tables store, and the
       small enums/counters fit trivially. Measured peak occupancy is 14 of 32,
       so the per-effect size is what pays: 152 -> 100 B (2026-12-23 audit). */
    int16_t card_id;            /* host card the effect belongs to */
    int16_t dur;                /* RB_TEMP_* duration kind */
    int16_t blade;
    int16_t score;
    int16_t cost;
    int16_t heart[8];
    int16_t need_heart[8];
    int16_t gained_card_id;
    int16_t gained_index;
    int16_t revert_kind;
    int16_t previous_value;
    int16_t previous_value2;
    char revert_text[48];
} RbTempEffect;

/* Rule 9.2.1.3 / 9.10: a 置換効果 replaces an event instead of performing it;
   9.10.2 lets the affected player order competing replacements and 9.10.2.3
   applies each at most once per event. */
/* Replacement effect (used by GameState at line 819). */
typedef struct {
    int card_id;
    int player_id;
    char original_event[64];
    int is_choice_based;
    int applied_this_event;
} RbReplacementEffect;

/* Measured peak occupancy over the full gate + soak corpus (2026-12-23):
   1. 16 is 16x headroom over that, and the only push site already refuses
   at the cap (game_state_abilities.c). Rust is a Vec. Was 64. */
#ifndef RB_MAX_ABILITY_INVALIDATIONS
#define RB_MAX_ABILITY_INVALIDATIONS 16
#endif
typedef struct {
    int card_id;
    char trigger[32];
    char duration[32];
    int created_turn;
} RbAbilityInvalidation;

/* Gained-ability store: owned dynamic slots + per-slot dynamic Ability vector
   (Rust HashMap<i16, Vec<Ability>>, unbounded). The old fixed
   [RB_GAINED_SLOTS][RB_GAINED_PER_SLOT] store silently refused registrations
   past 8 cards / 4 abilities. Every slot and its Ability array is heap-owned;
   rb_gained_store_free releases them at match destruction. A zeroed GameState
   is a valid empty store. */
typedef struct {
    int card_id;
    Ability *abilities;
    int n;
    int cap;
} RbGainedSlot;

/* GameState.cards_activated_this_turn capacity. Rust is a Vec<i16> per-turn
   membership list; measured peak over the full gate + soak corpus is 3
   entries, so 64 is >20x headroom. Was RB_MAX_CARD_IDS (4096). */
#ifndef RB_MAX_ACTIVATED_THIS_TURN
#define RB_MAX_ACTIVATED_THIS_TURN 64
#endif

/* Restriction tables (prohibition / prohibition_effects). Rust stores both as
   Vec<String> with no cap. The C used fixed [count][width] arrays and dropped
   entries at the count cap / truncated at the width. Both lists are now owned
   dynamic pointer vectors of heap strings (no fixed capacity, no width cap);
   rb_prohibition_add / rb_prohibition_effect_add still dedupe exact repeats.
   RB_MAX_PROHIBITIONS is retained as a compatibility macro for profile
   overrides and no longer bounds storage. RB_PROHIBITION_WIDTH remains the
   bound of callers' local note-formatting buffers. */
#ifndef RB_MAX_PROHIBITIONS
#define RB_MAX_PROHIBITIONS    256
#endif
#ifndef RB_PROHIBITION_WIDTH
#define RB_PROHIBITION_WIDTH   256
#endif

/* Performance-snapshot history. Rust keeps an unbounded Vec
   (GameState.performance_snapshots). The C used to keep a fixed 64-entry ring
   that silently DROPPED history when full -- measured FULL over the corpus.
   It is now a heap-grown vector: capacity starts at RB_SNAPSHOT_INIT_CAP and
   doubles on demand, so `g->snapshots[i]` stays the same syntax for readers.
   A console profile can set RB_SNAPSHOT_CAP_MAX to bound it (pushes beyond the
   cap are dropped, as before); 0 means unbounded like Rust. */
#define RB_SNAPSHOT_INIT_CAP 16
#ifndef RB_SNAPSHOT_CAP_MAX
#define RB_SNAPSHOT_CAP_MAX 0
#endif
/* Rust keeps the moved batch in a Vec with no small cap; the 20-card
   threshold conditions (card_count_condition over preceding_moved, e.g.
   PL!HS-pb1-012) can never be satisfied at 8. Raised after measuring
   parity_mill_deck 44 -> 26 in an isolated copy. */
#define RB_MAX_RECENTLY_MOVED 64
#define RB_MAX_REVEALED_CARDS RB_MAX_ZONE
/* Revealed-card provenance, mirroring Rust RevealedCardMeta.reveal_type
   (core/types.rs:143). Two bits per card, index-aligned with
   revealed_cards[]; every logic consumer of the meta only distinguishes
   Yell|ReYell from the rest (transport.rs:315-319, event_bus.rs:99-104,
   modifiers.rs:3600-3606). UNTRACKED (0) is also the "no meta" value that
   falls back to yell_occurred, matching Rust's synthetic-fixture fallback. */
#define RB_REVEAL_KIND_BYTES ((RB_MAX_REVEALED_CARDS + 3) / 4)
enum {
    RB_REVEAL_UNTRACKED = 0,
    RB_REVEAL_ABILITY   = 1,
    RB_REVEAL_COST      = 2,
    RB_REVEAL_YELL      = 3
};
/* P2 step 8: rb_entry_cost() / rb_entry_effect() / rb_entry_destination() now
   decode into RbResolverTrees.entry on the current entry's resolver (owned for
   the whole resolution); the former GameState-wide keep-alive ring is gone. */

/* batch_movements / position_change_events entry types (must precede GameState) */
typedef struct {
    int moved_card_id;
    int source_zone;
    int dest_zone;
    int cause_player_id;
    /* Rust MovementEvent.cause_card_id (game_state/mod.rs). Distinct from
     * cause_player_id: `eval_group`'s temporal this_turn arm keys on the CAUSE
     * CARD (card.rs:1642-1655), so without this the arm cannot be ported
     * faithfully. */
    int cause_card_id;
    int effect_only;
} RbBatchMovement;
typedef struct {
    int card_id;
    int position;
    /* Rust PositionChangeEvent.old_area / old_position, needed by the
     * `area_direction:"from"` condition arm (2 corpus nodes). Added 2026-10-04:
     * without it the "from" direction cannot be evaluated at all, because the C
     * only recorded the DESTINATION. APPENDED - never inserted; see the note on
     * field order above GameState. */
    int old_position;
} RbPositionChangeEvent;

/* Rust GameState.rule_log capacity: LOG_BOUND_RULE = 500 desktop, 60 under
 * compact_state (mod.rs:1602-1606), newest-kept. Overridable per platform:
 * the buffer is diagnostic-only and heap-allocated on first push, and a
 * console that displays five 48-column rows does not need desktop's bound.
 * Defined HERE, before GameState, because the pointer member's element type
 * is RB_GSC_RULE_LOG_LINE_MAX - a #define after the struct is a compile error.
 * -DRB_COMPACT_STATE selects Rust's compact_state bounds (60 x 128);
 * -DRB_TINY_STATE selects Rust's GBA bound (LOG_BOUND_RULE = 0: no rule log
 * at all, so gsc_rule_log_push compiles to a no-op). TINY wins over COMPACT
 * when both are defined, and an explicit -DRB_GSC_RULE_LOG_* still wins over
 * either. The array is never declared inline (rule_log is a pointer), so the
 * 0 bound needs no non-standard zero-length array: MAX 0 disables the push
 * and LINE_MAX stays 1 so the pointer's element type is a legal C type. */
#ifdef RB_TINY_STATE
#ifndef RB_GSC_RULE_LOG_MAX
#define RB_GSC_RULE_LOG_MAX 0
#endif
#ifndef RB_GSC_RULE_LOG_LINE_MAX
#define RB_GSC_RULE_LOG_LINE_MAX 1
#endif
#endif
#ifdef RB_COMPACT_STATE
#ifndef RB_GSC_RULE_LOG_MAX
#define RB_GSC_RULE_LOG_MAX 60
#endif
#ifndef RB_GSC_RULE_LOG_LINE_MAX
#define RB_GSC_RULE_LOG_LINE_MAX 128
#endif
#endif
#ifndef RB_GSC_RULE_LOG_MAX
#define RB_GSC_RULE_LOG_MAX 500
#endif
/* A Vec<String> needs the strings, not just a count. */
#ifndef RB_GSC_RULE_LOG_LINE_MAX
#define RB_GSC_RULE_LOG_LINE_MAX 256
#endif

typedef struct RbCostTx {
    int pending_energy_payment;
    int stage_select_intent;
    AbilityEffect *seq_resume;  /* owned deep clone */
    int seq_index;
    int optional_skipped;
    int deferred_host;          /* -1 = none */
    AbilityEffect *parked;      /* owned deep clone */
    int choice_armed;
    int depth;
    /* choice_condition prompt index -> original cost->child index (filtered branches). */
    int choice_indices[8];
    int n_choice_indices;
} RbCostTx;

#define RB_LOOK_POOL_CAP 64

typedef struct RbLookPool {
    int cards[RB_LOOK_POOL_CAP];
    int n;
    int from_deck;
    int owner;
    char origin[32];
    int taken;
} RbLookPool;

typedef struct RbLookTx {
    RbLookPool pool[2];
    int  or_gate_issued;
    char or_answer[32];
    int  reveal_ids[RB_MAX_ZONE];
    int  n_reveal_ids;
    const AbilityEffect *pending_select;    /* alias, not owned */
    const AbilityEffect *reprompt_followup; /* alias, not owned */
    int  select_discard[2];                 /* -1 init */
    char select_remainder[2][32];
    int  pool_select_offered;
    int  answer_rejected;
    const char *reveal_ctype;               /* points at effect string */
    int  reveal_cost_limit;                 /* -1 init */
    const char *reveal_cost_op;
    const AbilityEffect *or_parent;         /* alias, not owned */
    int  or_resume;
} RbLookTx;

/* P2 step 7: ONE owner for every heap-copy AbilityEffect created during a
   resolution — compound.c sequential step copies, custom.c routed clones,
   look/move card-type override copies, resolver awaiting continuation vectors
   and parked paused commands. The arena is append-only for the lifetime of the
   match and released by rb_game_destroy; every root it holds is an independent
   deep clone (or an adopted independent root), so no other owner may
   rb_effect_free it and nothing tracks pins, frames or reachability. */
typedef struct {
    AbilityEffect **roots;
    int n;
    int cap;
} RbEffectArena;

/* Deep-clone src into the arena and return the clone (NULL on OOM). */
AbilityEffect *rb_effect_arena_clone(struct GameState *g, const AbilityEffect *src);
/* Adopt an independently-owned root (never a node inside another tree). */
int            rb_effect_arena_own(struct GameState *g, AbilityEffect *e);
/* 1 when e is an arena root or a node inside one (used by rb_game_destroy to
   keep ambiguous continuation aliases from being freed twice). */
int            rb_effect_arena_contains(const struct GameState *g, const AbilityEffect *e);
/* Release every root and the root vector (rb_game_destroy). */
void           rb_effect_arena_free(struct GameState *g);

/* Deferred 登場 heart increase dated 「相手のライブ開始時」
   (mirrors Rust PendingOpponentLiveStartHeartMod). */
#define RB_PENDING_LIVE_START_HEART_MOD_CAP 16
typedef struct RbPendingLiveStartHeartMod {
    int player_seat;
    int has_card_count;
    int card_count;
    int value;
    int n_colors;
    int colors[8];
    int source_card_id;
    char effect_text[128];
} RbPendingLiveStartHeartMod;

typedef struct GameState {
     RbPlayer p[2];
     int      stage_hearts[2][8];
     /* Option<[u8;8]> validity for stage_hearts (Rust: player.stage_hearts). Set
        where rb_rebuild_stage_hearts_with_yell records the performance total, so
        a recorded-but-empty total is distinguishable from "never recorded". */
     int      stage_hearts_valid[2];
     RbMods   mods;

    RbAbilityQueue queue;
    /* P2 step 6: activation_keepalive / activation_keepalive_valid /
       activation_act moved onto RbResolverState.trees (one owner per
       resolution, released with rb_resolver_state_free). */
    int      live_set_limit_reduction[2];
    int      yell_count_mod[2];   /* per-player modify_yell_count delta (live.c do_yell) */
    int16_t  activating_card;     /* currently resolving card id (mirrors gs.activating_card) */
    /* TOMBSTONE 2026-10-04 (field census): `pending_energy_payment` is DELETED.
   It had 0 writers and 0 readers tree-wide. The behaviour it claimed to hold
   is ALREADY LIVE and lives somewhere else: Rust's twin is NOT on GameState at
   all but on the resolver -- `AbilityResolver.awaiting.energy_payment: Option<u8>`
   (engine/src/ability/resolver.rs:198), written at effects/energy.rs:568 and
   cleared at ability/cost/handlers.rs:1404 / :1427 / :1676. The C carries that
   state as the file-static `s_pending_energy_payment` in src/ability/cost.c
   (:25 declared, :2083 read, :1774 / :2053 cleared), which is LIVE. A GameState
   member was therefore never a twin of anything: it was a second, unwritten
   copy of a resolver-local that already exists. */
    int16_t  last_cost_waited_members[RB_STAGE_SIZE]; /* members put to wait by last cost */
    int      n_last_cost_waited_members;
    char     yell_source[2][16];   /* per-player modify_yell_source override (live.c do_yell) */
    /* ── Moved here from RbLiveSnapshot. These are GameState data (Rust
     * core/game_state/mod.rs) that was parked on the snapshot struct, so nothing
     * could read them: `g->cards_paid_cost_this_turn` failed to compile with
     * "'GameState' has no member named ...".
     * Until they lived here, condition.c had NO `paid_cost_this_turn` branch at
     * all, so `comparison_type:"cost"` was a `cost >= 0` tautology on
     * PL!-pb2-021-N. Rust's arm is a separate early branch at
     * ability/condition/card/comparison.rs:60-70, AHEAD of the cost path at :74/:90. */
    /* record_cost_paid (mod.rs:404-414): current_entry().card_id, pushed if not
     * already present. 5 Rust callers: cost/handlers.rs:1389,1477,
     * choice.rs:734,763,948. Also unblocks condition.c's `comparison_type:"cost"`
     * arm, which is currently a `cost >= 0` tautology on PL!-pb2-021-N. */
    int  cards_paid_cost_this_turn[RB_MAX_ZONE];
    int  n_cards_paid_cost_this_turn;
    /* Rust GameState.cards_activated_this_turn: Vec<i16> (game_state/mod.rs:165),
     * a PER-TURN SET OF CARD IDS - pushed by record_ability_activation, drained
     * by the PB2-010-P＋ / PB2-040-L auto-ability scans
     * (abilities.rs:3061/3110/3164/3173), cleared at modifiers.rs:2024.
     * RB_MAX_CARD_IDS is the right bound: this is a per-card set within one
     * turn, the same shape the engine already sizes moved_this_turn[] and
     * cards_appeared_this_turn[] to, so it adds ~8 KB to a 781 KB GameState.
     * NOTE: the reader at abilities.rs:3061+ has NO C counterpart at all yet -
     * those are the clear_blade_set / clear_score_set / clear_blade_type /
     * remove_cost_modifier_set calls that undo a temporary effect, and they are
     * the correct wiring targets for the nine rb_mods_* setters/clearers that
     * still have 0 C callers. */
    /* Rust type is Vec<i16> (see the comment above); every stored value is a
       card id (0..RB_MAX_CARD_IDS-1), so int16 is exact. Was `int`
       (2026-12-23 RAM audit). */
    int16_t cards_activated_this_turn[RB_MAX_ACTIVATED_THIS_TURN];
    int  n_cards_activated_this_turn;
    /* cheer_revealed_cards / _mut (mod.rs:931, :1037) are SmallVec<[i16;8]>;
     * produced at phases.rs:405, consumed at move/mod.rs:1583.
     * STILL 0 writers / 0 readers (field census 2026-10-04) — kept, not deleted,
     * because Rust reads them for real: `cheer_revealed_cards_mut` fills the
     * performer's buffer at turn/phases.rs:405-408, and TWO in-scope consumers
     * read it — `resolve_source_revealed_cards` (ability/effects/move/mod.rs:1580-1621,
     * which DRAINS the buffer and falls back to a zone-filtered `revealed_cards`
     * only when it is empty) and `revealed_count` (ability/dynamic_count.rs:159-180,
     * the `count_type == "revealed_cards"` arm). So this is a missing twin, not a
     * phantom. All three legs are located:
     *   PRODUCER  src/turn/live.c:676-679 — immediately after the `g->revealed_cards`
     *            push (the twin of phases.rs:396-398) and before
     *            `g->yell_occurred = n_yell > 0;` (the twin of phases.rs:421), append
     *            each `yell_cards[i]` to the performer's cheer buffer by seat.
     *            `set_cheer_count_by_id` (phases.rs:409) is the same site and its C
     *            twin `rb_gsc_set_cheer_count_by_id` already exists
     *            (src/core/game_state_core.c:423) but has no caller.
     *   CONSUMER 1 src/ability/effects/move.c:1780 `rb_move_resolve_source_revealed_cards`
     *            — add the `cheer_is_empty` branch ahead of the :1783-1807 filter loop.
     *   CONSUMER 2 src/ability/dynamic_count.c:681 — the C comment there states the C
     *            "does not maintain a separate cheer pool, so step 1 always falls
     *            through"; that is the gap, and closing it needs this field.
     * BLOCKED-ON: src/ability/effects/move.c:1780 AND
     *   src/ability/dynamic_count.c:683 — both consumers. The producer site
     *   (src/turn/live.c:676-679) is MINE and is deliberately NOT landed alone:
     *   a producer with no consumer is the same defect wearing a different hat. */
    int  player1_cheer_revealed_cards[8];
    int  n_player1_cheer_revealed_cards;
    int  player2_cheer_revealed_cards[8];
    int  n_player2_cheer_revealed_cards;
    /* push_revealed_cost_card (mod.rs:1091-1110); callers handlers.rs:1286,
     * choice.rs:1673,1928. Cost-reveal provenance.
     * STILL 0 writers / 0 readers (field census 2026-10-04) — kept, not deleted,
     * because Rust reads it for real in FOUR in-scope places:
     * `remove_revealed_cost_card` (core/game_state/modifiers.rs:2055-2059) and
     * `remove_from_source_hands` (:2080-2082), both of which are E5/E6 and are
     * themselves blocked on this producer; `choice.rs:3377` (`.last()`); and
     * `move/mod.rs:368 / :1831 / :1955` (`.iter()` / `.contains()`).
     * BLOCKED-ON: src/ability/cost.c — port `GameState::push_revealed_cost_card`
     *   (core/game_state/mod.rs:1091-1110: set semantics, newest-last, bounded) and
     *   call it from the twin of ability/cost/handlers.rs:1286. Second producer site:
     *   src/ability/choice.c at the twins of ability/choice.rs:1673 and :1928 (that
     *   file is contested by a re-fire fix). Readers to wire once produced:
     *   src/ability/effects/move.c at the twins of move/mod.rs:368 / :1831 / :1955,
     *   and src/core/modifiers.c at :2055 / :2080 for E5/E6.
     * Note Rust also drops the parallel `revealed_cost_card_meta[index]` in this
     *   push (mod.rs:1101-1109) and C has no field for it — same shape as
     *   `revealed_card_meta`, already recorded above `clear_revealed_cards`. It is
     *   display-only in Rust, so it is NOT part of the port. */
    int  revealed_cost_cards[RB_MAX_ZONE];
    int  n_revealed_cost_cards;

    /* Rust GameState.turn_area_movements: SmallVec<[MovementEvent;4]>
     * (game_state/mod.rs:250), pushed only in push_movement_event's stage->stage
     * arm (modifiers.rs:1938), read at abilities.rs:549 and mod.rs:986-1000,
     * cleared at modifiers.rs:2015. C had only the scalars last_area_move_*,
     * which cannot express "this turn, in order". */
    RbBatchMovement turn_area_movements[RB_MAX_RECENTLY_MOVED];
    int n_turn_area_movements;
    /* Heap-grown history (see RB_SNAPSHOT_INIT_CAP). Reserve before writing;
       readers index it exactly as the old inline array. */
    RbLiveSnapshot *snapshots;
    int      n_snapshots;
    int      cap_snapshots;
    /* First-occurrence (card_id, colour) union of the need-heart entries captured
       at every live window; the restore replays this instead of each snapshot.
       See RbPerfNeedHeartUnion. */
    RbPerfNeedHeartUnion perf_need_heart_union;
    int      recently_moved[RB_MAX_RECENTLY_MOVED];
    int      n_recently_moved;
    /* TOMBSTONE (R3f-4): `those_cards` / `n_those_cards` DELETED. It was a
       global duplicate of RbResolverState.selection.moved_cards, which
       already owns the "cards moved by this resolution" list with the
       resolver's lifetime. Readers use RbCondCtx.moved_cards,
       rb_entry_trigger_moved_cards, or rb_resolver_moved_*; writers use
       rb_resolver_moved_assign / rb_resolver_moved_push. Rust has no
       GameState.those_cards field. */
    int      recently_appeared[RB_MAX_RECENTLY_MOVED]; /* cards that appeared this turn */
    int      n_recently_appeared;
    int      recently_state_changed[RB_MAX_RECENTLY_MOVED]; /* cards whose state changed this turn */
    int      n_recently_state_changed;
    /* trigger.rs:524-535 -- trigger_instance_count counts the matching
       from/to transitions in this window (「メンバーがウェイト状態になるたび」
       creates one standby entry PER matching transition). Rust keeps the
       RecordedState pair beside the card id; the C window only kept ids, so
       the count was unavailable. First char of the state string ('a'/'w'/
       'r'), same encoding as turn_state_changes[r][2]/[3]. */
    signed char recently_state_changed_from[RB_MAX_RECENTLY_MOVED];
    signed char recently_state_changed_to[RB_MAX_RECENTLY_MOVED];
    RbBatchMovement batch_movements[16];
    int n_batch_movements;
    RbPositionChangeEvent position_change_events[16];
    int      n_position_change_events;
    /* Owned dynamic working-pool storage (Track F): grows on demand; capacity
       in cap_selected_cards. Zeroed GameState is a valid empty pool
       (selected_cards == NULL, cap == 0); rb_game_init/test_game_new seed the
       initial RB_MAX_RECENTLY_MOVED capacity and rb_game_destroy frees it. */
    int     *selected_cards; /* cards chosen by a select_cards/select/look_and_select choice */
    int      cap_selected_cards;
    int      n_selected_cards;
    /* TOMBSTONE 2026-10-04 (field census): `assignment[]` + `n_assignment` are
   DELETED. 0 writers, 0 readers, and -- unlike the rest of this group -- no
   Rust member either: a whole-tree search of engine/src + engine/tests finds
   ZERO occurrences of an `assignment` field or accessor. Rust's alt-cost solver
   never puts the chosen assignment on the state either: `find_distinct_assignment_k`
   (turn/phases.rs:1603-1629) returns `Option<Vec<i16>>` by value, and the C's
   faithful twin `rb_find_distinct_assignment_k` (src/turn/phase.c:1090-1105)
   writes into a CALLER-SUPPLIED `out[]` and returns the count. So the value
   never lives on GameState in either engine and the member was reading as
   coverage for a buffer that provably cannot be filled from anywhere.
   NB `n_assignment` is distinct from `ptc_card`/`ptc_hand`/`ptc_area`, which are
   the live play-time-alt-cost context and DO have readers. */
     int      live_success[2];
     int      live_score[2];
     int      live_batch_mode;
     int      live_victory_pending;
     int      live_victory_stage;
     /* Per-card pre-trigger score snapshot. Rust stores it as
        `HashMap<i16, i16>` (pre_score_flat, turn/live/resolution.rs:973-978:
        card id -> ModifierEntry::total() as i16), so int16 is the oracle's own
        width, not a guess. Was `int` (2026-12-23 RAM audit): 32 768 -> 16 384 B. */
     RbSparseI16 live_pre_score[2]; /* key = card id, default 0 (Rust HashMap<i16,i16>) */
     int      live_pre_valid[2];

    int      p1_live_won;       /* Rule 8.4.13: P1 won the live (placed to success) this turn */
    int      p2_live_won;       /* Rule 8.4.13: P2 won the live (placed to success) this turn */
    /* live-surplus / no-excess flags (mirror live.rs::compute_surplus_and_flags +
        record_pretrigger_live_results). Zeroed by rb_game_init. */
    int      self_live_surplus_count;
    int      opponent_live_surplus_count;
    int      live_surplus_ready_this_turn;
    int      p1_live_success_no_excess;
    /* Rust ConditionContext::no_excess_heart_flag (ability/condition/state.rs:15-24)
     * is a TWO-VALUE read of these two GameState flags, not a reconstruction from
     * score snapshots:
     *   if player.is_first_attacker { self_no_excess_heart_this_turn }
     *   else { opponent_live_no_excess_heart_this_turn }
     * The C has no counterpart and was approximating the answer from score
     * snapshots, which is why `eval_no_excess` is not faithful. */
    int      self_no_excess_heart_this_turn;
    int      opponent_live_no_excess_heart_this_turn;
    int      p2_live_success_no_excess;
    /* state_change_condition tracking (mirrors Rust recently_state_changed /
       turn_state_changes). Set when a member's orientation actually flips during
       rb_effect_change_state; cleared at turn rollover. from/to are orientation
        indices (0=active/none,1=wait) keyed by card id. */
#ifdef RB_PROFILE_TIGHT
    /* Card ids < 4096 and states 0/1 fit int16_t; accessed by scalar index only. */
    int16_t  turn_state_changes[64][4];
#else
    int      turn_state_changes[64][4]; /* [activating_card, target_card, from_state[0], to_state[0]] */
#endif
    int      n_turn_state_changes;
    /* 1 bit per card each: the values are only 0 (active/none) or 1 (wait).
       Was int8_t[RB_MAX_CARD_IDS] each (8192 B); now 512 B each. Access ONLY
       through rb_state_change_get_from/to and rb_state_change_set below. */
    uint8_t  state_change_from[RB_MAX_CARD_IDS / 8];
    uint8_t  state_change_to[RB_MAX_CARD_IDS / 8];
    int      state_change_triggering;
    int      last_wait_to_active_count; /* count of wait→active flips this turn */
    int      revealed_cards[RB_MAX_REVEALED_CARDS]; /* cards revealed by yell/re_yell */
     int      n_revealed;
     unsigned char revealed_kind[RB_REVEAL_KIND_BYTES]; /* RB_REVEAL_* per card, lockstep */
     int      yell_occurred;
     int      performance_resume_pending;
     int      performance_resume_player;
     int      performance_resume_yell_cards[RB_MAX_ZONE];
     int      performance_resume_n_yell_cards;
     int      performance_resume_blade_hearts[8];
     int      performance_resume_note_icons;
     int      performance_resume_yell_flag;
     int      last_draw_count;   /* mirror AbilityResolver.step_state.last_draw_count */
    int      last_surplus_loss_count[2]; /* gain_surplus_heart: surplus hearts gained/lost this live (misc.rs) */
     int      re_yell_occurred;  /* a re_yell effect fired this live */
     int      re_yell_blade_hearts[8]; /* hearts harvested by perform_yell, applied to live */
     int      re_yell_note_icons;
     int      re_yell_pending;
     int      re_yell_owner;
    int      last_energy_placed_by_effect;
    int      last_energy_placed_by_player;
    int      last_area_move_card_id;
    int      last_area_move_by_player;
    int      active;
    int      first_attacker;
    int      second_attacker;
    int      turn;
    int      winner;
    RbPhase  phase;
    int      rps[2];
    int      rps_winner;           /* -1=none, 0=p1, 1=p2, 2=tie */
    int      player1_rps_choice;   /* RPS choice for player 1: -1=none, 0=rock, 1=paper, 2=scissors */
    int      player2_rps_choice;   /* RPS choice for player 2: -1=none, 0=rock, 1=paper, 2=scissors */
    int      mulligan_selecting[2]; /* 1 if mulligan selection in progress per player */
    int      mulligan_done[2];     /* per-player mulligan done flag */
    int      live_set_player;
    RbBag    resolution;             /* resolution zone (temp holding) */
    /* Rust ResolutionZone.owners (core/game_state/mod.rs), the half of the zone
     * that says WHO yelled each card. check_invalid_resolution_zone
     * (game_state_core.c) returns each card to its yeller; without this the C
     * assumes the active seat, so a P2 yell card lands in P1's waitroom -
     * already observable, counted inside parity_draw_flat and parity_sequential.
     * Parallel array, index-aligned with `resolution`. */
    uint8_t  resolution_owners[RB_MAX_ZONE];
    int      n_resolution_owners;
    RbBag    exclusion_zone;         /* cards excluded from the game */
     /* Owned dynamic vector (Rust Vec<TemporaryEffect>, unbounded). Use
        rb_temp_effect_new(); capacity grows by doubling and rb_game_destroy
        frees it. Zeroed GameState is a valid empty vector. */
     RbTempEffect *temp_effects;
     int      n_temp_effects;
     int      cap_temp_effects;
     RbDelayedGainedEffect *delayed_gained_effects;
     int      n_delayed_gained_effects;
     int      cap_delayed_gained_effects;

    int      stage_arrived[2][RB_STAGE_SIZE]; /* set when a member was deployed this turn (baton arrival-ban, Rule 9.6.2.1.2.1) */
    int      baton_touch_used[2];             /* baton used this play-action (once-per-action limit) */
    int      baton_last_vacated_area[2];      /* stage area vacated by the most recent baton (mirrors Rust last_vacated_stage_area) */
    int      current_is_baton;                /* context flag threaded to effect/trigger evaluation */
    int      player_cannot_activate[2];      /* restriction: that player may not activate abilities */
    int      cannot_active_cards[RB_MAX_ZONE]; /* restriction: per-card cannot-activate (delayed/next-turn) */
    int      n_cannot_active_cards;
    /* Restriction lists: owned dynamic vectors of owned heap strings (no fixed
       count or width cap). `prohibition[i]` still yields `char *` for readers.
       cap_* is the allocated slot count. n_* may be reset to 0 by turn/phase
       rollover; the array slots remain owned and are freed on overwrite or in
       rb_game_destroy (which frees every slot up to cap_*). */
    char   **prohibition;                 /* restriction: "type:destination" notes */
    int      n_prohibition;
    int      cap_prohibition;
    char   **prohibition_effects;         /* dynamic effects (e.g. cannot_place) */
    int      n_prohibition_effects;
    int      cap_prohibition_effects;
    /* Measured peak 0 over the full gate + soak corpus (2026-12-23 [MEM_PEAK]),
       so 16 entries (1 280 B) is ample. Was 32. */
    /* Owned dynamic vector (Rust Vec<ReplacementEffect>, unbounded). */
    RbReplacementEffect *replacement_effects; /* mirrors Rust replacement_effects */
    int      n_replacement_effects;
    int      cap_replacement_effects;
    /* ── tracking.rs (ported) ── */
    int      turn1_abilities_played[64]; int n_turn1_abilities_played;
    /* TOMBSTONE 2026-10-04 (field census): `turn2_abilities_played[64]` is DELETED
   (0 writers, 0 readers). Rust does not have a live turn-2 ledger either:
   `GameState.turn2_abilities_played` (core/game_state/mod.rs:132) is only
   initialised (:609) and cleared (core/game_state/tracking.rs:8) -- there is NO
   push site in engine/src -- and its only reader is the display projection
   `game/display.rs:1928-1929`, i.e. T8 Q2 read-only projection, OUT OF SCOPE.
   So this is WRITE-ONLY in Rust as well as in C: a twin of nothing.
   `n_turn2_abilities_played` is KEPT because src/core/tracking.c:41 still
   writes it and that file is another agent's; it remains 1 writer / 0 readers.
   BLOCKED-ON: src/core/tracking.c:41 -- delete `g->n_turn2_abilities_played = 0;`
   once this array deletion has landed everywhere. Keeping the counter is
   harmless (it is never read) but it is the shape the census warns about: a
   writer maintaining a length for a buffer nothing fills. */
    int      n_turn2_abilities_played;
    int      player1_cheer_blade_heart_count;
    int      player2_cheer_blade_heart_count;
    RbBag    last_resolution_cards_p1;
    RbBag    last_resolution_cards_p2;
    int      cheer_check_base; /* -1 = None */
    int      cheer_checks_required;
    int      cheer_checks_done;
    int      cheer_check_completed;
    RbYellMod yell_count_modifiers[32]; int n_yell_count_modifiers;
    int      baton_touch_count_p1;
    int      baton_touch_count_p2;
    int      baton_touch_arriving_card_ids[16]; int n_baton_touch_arriving_card_ids;
    int      baton_touch_zero_cost;
    int      baton_touch_replaced_member_cost; /* -1 = None */
    int      baton_touch_replaced_member_id;  /* -1 = None */
    int      baton_touch_arriving_card_id; /* -1 = None */
    /* TOMBSTONE 2026-10-04 (field census): `areas_placed_this_turn[16]` is DELETED
   (0 writers, 0 readers). Rust's twin is `GameState.areas_placed_this_turn:
   SmallVec<[String; 8]>` (mod.rs:156), initialised at :622 and cleared by
   `clear_area_placement_tracking` (core/game_state/modifiers.rs:1701-1703) --
   and nothing else in engine/src touches it: no push site, no condition or
   effect reads it. Its ONLY reader is `game/display.rs:1849` (T8 Q2, OUT OF
   SCOPE). So the C member was a 0W/0R twin of a Rust field that is itself
   write-nothing/read-for-display.
   `n_areas_placed_this_turn` is KEPT (src/core/tracking.c:21 writes it, that
   file is another agent's); it stays 1 writer / 0 readers.
   BLOCKED-ON: src/core/tracking.c:21 -- delete the line. */
    int      n_areas_placed_this_turn;
    int      cards_appeared_this_turn[64]; int n_cards_appeared_this_turn;
    /* TOMBSTONE 2026-10-04 (field census): `auto_ability_trigger_counts[32]` is
   DELETED (0 writers, 0 readers). Rust's twin (mod.rs:154 `HashMap<CardId, u8>`)
   is initialised at :621 and cleared by `clear_auto_ability_trigger_tracking`
   (modifiers.rs:1729-1731) and nothing else: no push site in engine/src, no
   gameplay reader. Sole reader is `game/display.rs:1885-1886` (T8 Q2, OUT OF
   SCOPE). `n_auto_ability_trigger_counts` is KEPT (src/core/tracking.c:10
   writes it). BLOCKED-ON: src/core/tracking.c:10 -- delete the line. */
    int      n_auto_ability_trigger_counts;
    int      position_change_occurred_this_turn;
    int      formation_change_occurred_this_turn;
    int      opponent_live_success_this_turn;
    int      opponent_choice_declined;
    /* CORRECTED 2026-10-04. This was `int game_state_history[64]`, but
     * rb_check_permanent_loop stores a **uint64_t FNV hash** here
     * (game_state_abilities.c:1439) and Rust's equivalent is `Vec<u64>`
     * (core/game_state/mod.rs:117). Truncating a 64-bit hash into `int` and then
     * sign-extending it on compare means **repetition detection can never fire**:
     * the stored value and the recomputed one disagree in the high 32 bits far
     * too often to ever compare equal. Rust-side this is already red.
     * Widened, not appended — this is a mid-struct change, so every object file
     * compiled against the previous layout is invalid. That is the same hazard the
     * append-only rule exists to contain; it is unavoidable for a width fix.
     * If you change this, move RB_GAMESTATE_BYTES_PINNED (test_harness_self.c)
     * and Makefile:3 in the SAME change. */
    uint64_t game_state_history[64]; int n_game_state_history;
    int      loop_detected;
    /* just_completed_ability_key — mirrors Rust's GameState.just_completed_ability_key.
        Set by rb_drain_ability_queue after each ability resolves so the auto-trigger
        scan can skip re-enqueueing the very ability that just fired (prevents an
        auto ability from recursively re-triggering itself). Key = (card_id<<16)|ability_idx. */
    int      just_completed_ability_key;
    /* batch_triggered_keys — per auto-trigger scan, the numeric (card_id<<16)|ability_idx
        keys already enqueued this batch. Mirrors Rust's this_batch_triggered_ability_ids
        so a single trigger event never enqueues the same watcher more than once. */
    int      batch_triggered_keys[64]; int n_batch_triggered_keys;
    /* ── temporal-condition tracking (mirrors GameState.has_card_moved_this_turn /
        debut_count_this_turn; position_change_occurred_this_turn already declared above) ── */
    /* bool per card, not a count: every writer stores 1 and every reader tests
       != 0. Rust's cards_moved_this_turn is a Vec<i16> membership set, so one
       BIT is exact -- this is now a bitset (was int, then uint8_t per card;
       2026-12-23 RAM audit). Read/write it through rb_moved_this_turn_get /
       _set / _clear_one / _clear below, never by indexing. */
    uint8_t  moved_this_turn[(RB_MAX_CARD_IDS + 7) / 8]; /* per-card: moved during current turn */
    /* TOMBSTONE 2026-10-04 (field census): `energy_placed_this_turn[2]` is DELETED
   (0 writers, 0 readers) and has NO Rust member at all -- zero occurrences of
   the identifier anywhere in engine/src or engine/tests. The per-player energy
   fact Rust actually keeps is not an array but a pair of accessors on GameState:
   `last_energy_placed_by_effect()` / `last_energy_placed_by_player()`
   (core/game_state/mod.rs:1015 / :1024), consumed at turn/actions/mod.rs:1504
   and at the each_time scan (game_state/abilities.rs:1842, :2268). Those have
   their own C members and are tracked separately -- note they are currently
   0-WRITER/10-reader and 0-WRITER/2-reader in the C, which is the NEXT defect in
   this family and is reported, not fixed here, because their writers live under
   src/ability/effects/ and that directory is another agent's. */
    int      debut_count_this_turn[2];         /* members debuted this turn per player */
    /* auto_event_mask[pl] — bitmask of auto/event triggers that occurred since the
        last trigger_auto_abilities_for_player scan (mirrors Rust's per-event
        auto-trigger queueing). rb_record_event sets bits; rb_fire_recorded_auto
        fires only the recorded triggers then clears the mask. */
    int      auto_event_mask[2];
    /* play recursion depth — guards rb_play_member against unbounded re-entrancy
        when a debut/baton effect itself places a member (which re-enters this fn). */
    int      play_depth;
    /* ── C6 keep-N-shuffle-rest (draw.rs::execute_both_hand_keep_shuffle_under) ──
        Resolver-persistent phase state. Phase 0 snapshots self's hand and prompts;
        phase 1 (after self's choice) moves self's non-selected under deck and
        prompts opponent; phase 2 moves opponent's non-selected under deck and
        resets. Snapshots are the hand at selection time; selected holds the kept
        positions chosen in each SELECT_CARD choice. */
    int      keep_shuffle_under_phase;
    int      keep_shuffle_under_count;
    int      keep_shuffle_under_snapshot[2][RB_MAX_HAND];
    int      keep_shuffle_under_snapshot_n[2];
    int      keep_shuffle_under_selected[RB_MAX_HAND];
    int      keep_shuffle_under_selected_n;
    /* Play-time cost reduction / alternative cost (Rust
        play_time_cost_reduction_hook, phases.rs:2143-2399):
          ptc_active            <=> game_state.play_time_cost_play.is_some()
                                    (a play is paused on the Yes/No prompt or,
                                    for the WaitStage plan, the payment prompt)
          ptc_card/hand/area    the paused PlayTimeCostPlay
          ptc_set/ptc_base      the alternative SET cost (or -1) / printed base
          ptc_accepted          game_state.play_time_cost_reduction_accepted:
                                -1 = None, 0 = Some(false), 1 = Some(true)
          ptc_sel_set/ptc_sel_n/ptc_sel[]
                                game_state.play_time_cost_selection:
                                Some(Vec<stage slot indices>) when ptc_sel_set
    */
    int      ptc_active;
    int      ptc_resuming;   /* legacy: set while re-entering a paused play */
    int      ptc_card;       /* card id being played */
    int      ptc_hand;       /* hand index of the card */
    int      ptc_area;       /* target stage area */
    int      ptc_set;        /* alternative cost value (accept), -1 = none */
    int      ptc_base;       /* printed base cost */
    int      ptc_accepted;   /* -1 unanswered, 0 declined, 1 accepted */
    int      ptc_sel_set;    /* play_time_cost_selection.is_some() */
    int      ptc_sel_n;      /* picked stage slots */
    int      ptc_sel[8];
    /* ── gained_card_abilities (mirrors GameState.gained_card_abilities:
        HashMap<i16, Vec<Ability>>). Runtime-gained abilities (「…を得る」effects)
        keyed by card_id. Stored as a flat array of (card_id, Ability) pairs with
        a count per card, since C has no HashMap. rb_card_gained_ability and
        rb_card_num_gained_abilities read/write this store. */
    RbGainedSlot *gained_slots;
    int      n_gained_slots;
    int      cap_gained_slots;
    /* TOMBSTONE 2026-10-04 (field census): `n_gained_cards` is DELETED (0 writers,
   0 readers) and has no Rust member either -- zero occurrences in engine/src or
   engine/tests. The distinct-card count is implicit in both engines and does not
   need a counter: Rust keys `gained_card_abilities` by CardId in a HashMap and
   keeps `gained_card_ids` index-aligned with it (mod.rs:183-184); the C uses the
   `-1` EMPTY-SLOT SENTINEL in `gained_card_ids[64]` and scans the whole array
   (src/core/game_state_abilities.c:165, :173-175 find/claim the slot;
   src/core/modifiers.c:1670-1677 walks it). `gained_card_n[i]` is the per-slot
   ability count and is live (5 writers / 10 readers). A separate slot count was a
   third, unread, parallel bookkeeping of something the sentinel already answers. */
    /* Owned dynamic vector (Rust Vec<AbilityInvalidation>, unbounded). */
    RbAbilityInvalidation *ability_invalidations;
    int      n_ability_invalidations;
    int      cap_ability_invalidations;
    /* ── entry-accessor decode lifetime ──
       P2 step 8: rb_entry_cost() / rb_entry_effect() / rb_entry_destination()
       decode into RbResolverTrees.entry on the current entry's resolver (see
       the entry-accessor block in src/core/game_state_abilities.c); the former
       GameState-level keep-alive ring (entry_keepalive[4] / _used / _next) is
       deleted. */
    /* ── recently_moved_from_zone (mirrors GameState.recently_moved_from_zone:
       Option<String>, engine/src/core/game_state/mod.rs:204) ──
       The FROM-zone label of the current recently-moved batch, written only by
       the set_recently_moved_batch choke point (modifiers.rs:1566) and cleared by
       clear_recently_moved_batch. It is the source that populates
       TriggerEvent.moved_from_zone (abilities.rs:424 / actions/mod.rs:1469), which
       is what a 移動時 condition gated on the source zone matches against. An empty
       string means None (no label), which is also the memset-zero state produced by
       rb_game_init.

       PLACED AT THE END OF THE STRUCT ON PURPOSE. It is semantically adjacent to
       `recently_moved` (RB_MAX_RECENTLY_MOVED entries above), but inserting it
       there would shift the offset of every field after it and silently
       invalidate any object file compiled against the previous header. Appending
       keeps all pre-existing offsets and orderings bit-identical; the only cost is
       that GameState grows by RB_TE_ZONE_SZ bytes. */
    char     recently_moved_from_zone[RB_TE_ZONE_SZ];
    /* ── card_appearance_source (mirrors GameState.card_appearance_source:
        SmallVec<[(i16, String); 4]>, engine/src/core/game_state/mod.rs:144) ──
        The zone a card debuted FROM, appended by rb_record_card_appearance
        (modifiers.rs:1377-1388) and dropped wholesale by
        rb_clear_card_appearance_tracking (modifiers.rs:1401-1404). Rust stores
        the source as a String; the C port stores the RbZone value the caller
        already passes to rb_record_card_appearance, and
        rb_get_card_appearance_source + rb_appearance_source_matches translate
        between the two spellings, so no new string allocation enters the
        state struct.

        This is what makes a 控え室から登場 gate expressible: the
        `appearance_source` condition field (decoded from the ability bytecode
        by vm.c build_appearance, e.g. PL!S-bp6-016-N) is compared against the
        zone recorded here for the ACTIVATING card. Before this field existed
        rb_record_card_appearance began with `(void)source;` and a HAND debut
        opened exactly the same prompt as a WAITROOM debut.

        PLACED AT THE END OF THE STRUCT ON PURPOSE, for the same reason as
        recently_moved_from_zone above: this list is semantically adjacent to
        `cards_appeared_this_turn` (line ~1458), but inserting it there would
        shift the offset of every field after it and silently invalidate any
        object file compiled against the previous header. Appending keeps all
        pre-existing offsets and orderings bit-identical. The zero state is
        "no appearance source recorded", which is also what rb_game_init's
        memset(g, 0, sizeof(*g)) produces. */
    int      card_appearance_source_card[RB_MAX_ZONE];   /* card_no index per entry */
    uint8_t  card_appearance_source_zone[RB_MAX_ZONE];   /* RbZone the card debuted from */
    int      n_card_appearance_source;

    /* Rust GameState.rule_log: Vec<String> (core/game_state/mod.rs:605),
     * bounded by LOG_BOUND_RULE = 500, newest-kept (mod.rs:1602-1606). This is a
     * buffer SEPARATE from the 32-slot condition-verdict ring, which drops on
     * overflow - routing the rule log into that ring makes the two logs destroy
     * each other's entries and keeps nine rb_gsc_* functions unroutable.
     * RB_GSC_RULE_LOG_MAX alone is not enough: it is a count, and a Vec<String>
     * needs the strings. APPENDED, never inserted - see the note above on why
     * field order is load-bearing.
     *
     * HEAP, ALLOCATED ON FIRST PUSH (2026-12-23 RAM audit). It used to be the
     * inline array `char rule_log[RB_GSC_RULE_LOG_MAX][RB_GSC_RULE_LOG_LINE_MAX]`
     * = 128 000 B of every GameState (and 128 000 B of the Dreamcast's .bss)
     * for a buffer that gsc_rule_log_push fills ONLY while
     * rb_ability_debug_enabled() is on - false in every default build.
     * `rule_log_len[]` (1 000 B) was deleted in the same audit: it was written
     * and shifted in parallel with the strings but had ZERO readers -- the
     * entries are NUL-terminated, so strlen is always available. The block is
     * process-lifetime, the same ownership model the keep-alive ring below
     * documents (there is no GameState destructor). */
    char   (*rule_log)[RB_GSC_RULE_LOG_LINE_MAX];
    int      n_rule_log;

    /* Rust LiveCardZone.face_up. Rust evicts a wrongly-set member AFTER the live
     * (actions/mod.rs:1733); the C evicted BEFORE. SHAPE CORRECTED 2026-10-03:
     * Rust's face_up is ONE FLAG PER ZONE (core/zones.rs:501), not per card —
     * `add_card(card_id, _face_up)` DISCARDS its per-card flag (zones.rs:1038),
     * so no per-card value exists to store. Hence [2], indexed by SEAT.
     * Declaring it [RB_MAX_LIVE_CARDS] invited per-card writes that Rust cannot
     * produce. ORDERING also matters: the flag must be written BEFORE
     * rb_check_timing (Rust phases.rs:343 writes, :349 checks) — writing it
     * afterwards silently does nothing. */
    uint8_t  live_face_up[2];   /* per SEAT */

    /* TOMBSTONE 2026-10-04 (field census): `constant_need_heart_global[4096][8]`
   and `constant_need_heart_global_set[4096][8]` are DELETED -- 98 304 bytes, the
   single largest dead allocation in GameState. Both were 0 writers and 0 readers,
   and the claim in the old comment above them was FALSE on two counts, both
   hand-proven:
     (1) "consumed by modify_required_hearts_global which is reachable from 3
         abilities" -- there are NO consumers. The C's
         `modify_required_hearts_global` (src/turn/triggers.c:954 CONSTANT arm,
         src/ability/effects/executor.c:222 effect arm) applies the amount DIRECTLY
         to each live card and never reads a ledger; Rust's does the same and does
         not read `constant_global_need_heart` either.
     (2) the member was on the WRONG STRUCT. Rust's twin is
         `GameModifiers.constant_global_need_heart` (core/game_modifiers.rs:194),
         i.e. on `mods`, not on GameState.
   Rust's gameplay life for the ledger is a take/compare/reapply inside
   `recalculate_constants` (core/game_state/modifiers.rs:613-626) whose only net
   effect is to re-establish `mods.need_heart_modifiers`, which the C already
   tracks through `mods.constant_need_heart` (the Per-player live TOTAL block
   below) -- that member is live and untouched. Rust's only READER of the field is
   the display projection `game/display.rs:1984-1986` (T8 Q2, OUT OF SCOPE), so
   the field is WRITE-ONLY in Rust too.
   Offset note: these were the LAST two members, so deleting them changes
   `sizeof(GameState)` and nothing else -- no later field shifts. The pin in
   tests/test_harness_self.c section A4 and the Makefile:3 figure moved in the
   same change (measured, not estimated). */
    /* TOMBSTONE (2026-12-26 single-runner convergence): `activation_next_child`
       DELETED. Inline activation tails now park as owned deep clones in
       entry.pending_actions just like queue-driven abilities. */
    /* TOMBSTONE (2026-12-27 R3f): `resolution_moved` / `n_resolution_moved`
       DELETED. The per-resolution Selection.moved_cards accumulator now lives
       on RbResolverState.selection.moved_cards (rb_resolver_moved_* helpers),
       matching Rust resolver.rs:235 and move/mod.rs:914. */
    /* P2 step 6: cont_keepalive / cont_keepalive_valid moved onto
       RbResolverState.trees (one owner per resolution). */
    /* Rust `deck_emptied_by_effect: Option<String>` (core/game_state/mod.rs:397):
       set by a deck-source move whose destination is the waitroom/discard and
       whose last draw emptied the main deck (move/source.rs:800-817). The next
       auto-ability scan for that seat refreshes the deck BEFORE resolving the
       abilities it just queued (abilities/event_bus.rs:854-870), so a card the
       mill put in the waitroom is shuffled back and can no longer be recovered
       from it (Q277). Encoded 0 = None, 1 = p1, 2 = p2: the field is zero-
       initialised (memset) and Rust's None must not read as "seat p1".
       APPENDED, never inserted. */
    int      deck_emptied_by_effect;
    /* R3f: unqueued host API resolver, MOVED into entries[0] on first push. */
    RbResolverState inline_resolver;
    uint8_t         inline_resolver_active;
    /* R3e-2: cost.c transient state, formerly 9 file-static globals. Kept on
       GameState (not per queue entry) because cost payment spans entry
       transitions (inline activation -> prompt answer -> deferred batch).
       Reset by rb_cost_tx_reset / memset + deferred_host=-1 in game init. */
    RbCostTx cost_tx;
    /* R3e-3: look.c transient state, formerly 16 file-static globals. */
    RbLookTx look_tx;
    /* R3f-2: turn-wide typed movement log, Rust
       `turn_movements: SmallVec<[MovementEvent; 8]>`
       (core/game_state/mod.rs:419, modifiers.rs:3195). Rust clones the same
       event into batch_movements and turn_movements; C keeps this log so
       moved_source_new_format / tm_event_matches translate verbatim instead
       of pooling unscoped relays. APPENDED, never inserted. */
#define RB_MAX_TURN_MOVEMENTS 64
    RbBatchMovement turn_movements[RB_MAX_TURN_MOVEMENTS];
    int             n_turn_movements;
    /* Rust `depth_first_cutoff: Option<u16>` (core/game_state/abilities/queue.rs:47).
       Set by resume_auto_ability_choice (turn/actions/mod.rs:1634) BEFORE
       resolving the promoted entry, and consumed by the first
       process_player_abilities_depth call as `pre_len`: entries queued at
       indices >= cutoff are excluded from the Rule 9.5.3.2 ordering-prompt
       pool and drained depth-first instead. Persists across the promoted
       ability's sub-choice round trips; 0 = None (memset-safe, cutoff >= 1).
       APPENDED, never inserted. */
    uint16_t        depth_first_cutoff;
    /* P2 step 7: append-only effect-copy arena (replaces the former seq_keep /
       custom_keep pin/GC pools). Owns every heap copy of a step/routed effect
       and every parked continuation clone for the match lifetime. APPENDED,
       never inserted. */
    RbEffectArena effect_arena;
    /* R4c-gsa: Rust GameState fields formerly held in file-static side tables:
       just_completed_moved (core/game_state/mod.rs:521),
       movement_event_counter (mod.rs:421), and process_current_ability's
       nesting depth / outer activating card. APPENDED, never inserted. */
    int16_t  just_completed_moved[RB_MAX_RECENTLY_MOVED];
    int      n_just_completed_moved;
    uint16_t movement_event_counter;
    int      pca_depth;
    int      pca_outer_activating;
    /* R4c-mod: Rust RevealMeta.owner (revealed_owner_plus1, 0=None) and
       Player.deck_refresh_pending_event (deck_refresh_pending[2]), formerly
       module-static in core/modifiers.c. APPENDED, never inserted. */
    unsigned char revealed_owner_plus1[RB_MAX_REVEALED_CARDS];
    unsigned char deck_refresh_pending[2];
    /* 登場 abilities dated 「相手のライブ開始時」 (PL!S-bp5-010-N / -011-N)
       queue their required-heart increase here until the target player's next
       live-start scan applies it. Mirrors Rust
       GameState.pending_opponent_live_start_heart_mods. APPENDED. */
    RbPendingLiveStartHeartMod pending_opp_live_start_heart_mods[RB_PENDING_LIVE_START_HEART_MOD_CAP];
    int n_pending_opp_live_start_heart_mods;
    /* Detached debut ability trees (engine.c rb_play_member_ex): a debut whose
       inline cost/effect opened a prompt detaches its decoded cost/effect from
       the stack Ability so the prompt can still walk raw pointers into them;
       rb_game_destroy releases the ones no keepalive owner reclaimed. Owned
       per-match dynamic vector (was a process-global s_detached_trees), so two
       GameStates never share retirement state. APPENDED, never inserted. */
    AbilityEffect **detached_trees;
    int      n_detached_trees;
    int      cap_detached_trees;
    /* Rust GameState.pending_success_replacement_card_id: Option<i16>, -1 =
       None. Moved off RbAbilityQueue (it is match state, not queue scratch). */
    int      pending_success_replacement_card_id;
    /* Rust process_pending_auto_abilities -> process_player_abilities_depth
       runs its post-loop TAS scan and clears this_batch_triggered_ability_ids
       even when the activating entry keeps the queue non-idle; C's early
       return on an open prompt skipped that cleanup. Set when a debut-side
       auto scan deferred its drain behind an in-flight answer prompt, so the
       answer tail can run the one complete_and_scan that Rust runs. APPENDED. */
    uint8_t  debut_scan_deferred;
} GameState;

/* Packed access to GameState.state_change_from/to (1 bit per card). The
   dense bytes held only 0/1, so a bit is exact; out-of-range reads are 0 and
   writes are ignored, like the guarded dense accesses they replace. */
static inline int rb_state_change_get_from(const GameState *g, int cid) {
    if (!g || cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return (g->state_change_from[cid >> 3] >> (cid & 7)) & 1;
}
static inline int rb_state_change_get_to(const GameState *g, int cid) {
    if (!g || cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return (g->state_change_to[cid >> 3] >> (cid & 7)) & 1;
}
static inline void rb_state_change_set(GameState *g, int cid, int from, int to) {
    if (!g || cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    uint8_t bit = (uint8_t)(1u << (cid & 7));
    if (from) g->state_change_from[cid >> 3] |= bit;
    else      g->state_change_from[cid >> 3] &= (uint8_t)~bit;
    if (to)   g->state_change_to[cid >> 3] |= bit;
    else      g->state_change_to[cid >> 3] &= (uint8_t)~bit;
}

/* Packed access to GameState.moved_this_turn (1 bit per card, same contract
   as the state_change pair above: out-of-range reads are 0, writes are
   ignored). */
static inline int rb_moved_this_turn_get(const GameState *g, int cid) {
    if (!g || cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return (g->moved_this_turn[cid >> 3] >> (cid & 7)) & 1;
}
static inline void rb_moved_this_turn_set(GameState *g, int cid) {
    if (!g || cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    g->moved_this_turn[cid >> 3] |= (uint8_t)(1u << (cid & 7));
}
static inline void rb_moved_this_turn_clear(GameState *g) {
    if (!g) return;
    for (size_t i = 0; i < sizeof(g->moved_this_turn); i++)
        g->moved_this_turn[i] = 0;
}

/* Deduped append to the dynamic restriction lists. Exact duplicates are
   redundant (readers scan for matches). Returns 1 if appended, 0 if already
   present or allocation failed. Remove drops matching entries from both lists
   and frees them (used when a temporary restriction expires). */
int rb_prohibition_add(GameState *g, const char *entry);
int rb_prohibition_effect_add(GameState *g, const char *entry);
void rb_prohibition_remove_text(GameState *g, const char *text);

/* ── Tracking (engine/src/core/game_state/tracking.rs) ── */
void rb_reset_keyword_tracking(GameState *g);
void rb_record_baton_touch(GameState *g, int player, int arriving_card_id);
int  rb_get_baton_touch_count(const GameState *g, int player);
void rb_clear_baton_touch_tracking(GameState *g);
void rb_add_yell_count_modifier(GameState *g, uint8_t player_slot, int32_t delta);
void rb_refresh_yell_sources(GameState *g);
uint8_t rb_effective_cheer_checks_required(const GameState *g, const char *player_id, uint8_t base);
int rb_perform_cheer_check(GameState *g, const char *player_id, uint8_t blade_count);
int rb_check_required_hearts(const GameState *g);
int rb_is_action_prohibited(const GameState *g, const char *action);
int rb_calculate_play_cost_reduction(const GameState *g, int pl, int hand_count,
                                    int card_id);

typedef struct {
    int available;
    int is_baton_touch;
} RbGeneratedArea;

typedef struct {
    int card_id;
    const RbGeneratedArea *available_areas;
    int n_available_areas;
} RbGeneratedActionParameters;

typedef struct {
    int action_type;
    RbGeneratedActionParameters parameters;
    int has_parameters;
} RbGeneratedAction;

typedef struct {
    RbGeneratedAction *actions;
    int count;
} RbGeneratedActionList;

RbGeneratedActionList rb_generate_action_candidates(const GameState *state);

/* ── Ability queue drain + owner lookup (engine/src/ability_queue.rs) ── */
int rb_owner_of_card(const GameState *g, int cid);
int rb_drain_ability_queue(GameState *g);
void rb_look_resume(GameState *g, int actor, int selected_idx, const char *destination, int is_select);
void rb_look_resume_indices(GameState *g, int owner, const int *indices, int n_indices,
                            const char *destination, const char *remainder_destination,
                            int discard_remaining, int is_select);
void rb_look_reset_all(GameState *g);
/* or_card_types gate answer (look.rs::handle_or_card_types), recorded by the
   SelectTarget answer path. */
void rb_look_record_or_answer(GameState *g, const char *t);
void rb_look_clear_or_gate(GameState *g);
const char *rb_look_or_answer(const GameState *g);
int rb_look_remove(GameState *g, int pl, int cid);
void rb_look_add(GameState *g, int pl, int cid);
void rb_look_clear(GameState *g, int pl);
/* Queue introspection / control (mirrors AbilityQueue methods) */
int rb_queue_is_idle(const GameState *g);
int rb_queue_has_entry_with_id(const GameState *g, int card_id, int ability_idx);
int rb_queue_start_next(GameState *g);
void rb_queue_complete_current(GameState *g);
int  rb_queue_make_entry(GameState *g, int card_id, int ability_idx);
int  rb_queue_enqueue(GameState *g, int card_id, int ability_idx,
                      int ability_index, const char *player_id,
                      const char *card_no);
int rb_queue_is_entry_available(const GameState *g, int idx);
int rb_queue_current_entry(const GameState *g);
void rb_queue_promote_entry(GameState *g, int from_index);
void rb_queue_promote_entry_by_abs(GameState *g, int absolute);
void rb_queue_set_current_entry(GameState *g, int absolute);
int rb_queue_has_pending_actions(const GameState *g);
void rb_queue_set_pending_actions(GameState *g, int count);
void rb_queue_store_pending_actions(GameState *g, AbilityEffect *const *actions, int count);
int rb_queue_resume_pending_actions(GameState *g);
int rb_queue_resume_pending_actions_for_owner(GameState *g, int actor, int host);
void rb_queue_reap_paused_keep(GameState *g);
int rb_queue_park_sequential_tail(GameState *g, AbilityEffect *const *actions, int count);
int rb_queue_take_pending_actions(GameState *g);
void rb_resume_position_change(GameState *g, int actor, const AbilityEffect *e, int host_cid, int selected_idx);

/* ── Ability queue: pop_constant_context / take_resolver / has_resolver ──
   Mirrors AbilityQueue methods for constant-evaluation context and resolver
   persistence. The C queue model uses a flat array with no per-entry resolver,
   so take_resolver and has_resolver are no-ops. */
void rb_queue_pop_constant_context(GameState *g);
int  rb_queue_take_resolver(GameState *g);
void rb_queue_set_resolver(GameState *g);
int  rb_queue_has_resolver(const GameState *g);

/* ── RNG (xorshift; deterministic given seed) ── */
void rb_seed(uint32_t s);
uint32_t rb_rand(void);
uint32_t rb_rng_checkpoint(void);
void rb_rng_restore(uint32_t state);
size_t rb_rand_range(size_t max);
typedef struct { uint64_t state; } RbLcg;
RbLcg rb_lcg_new(uint64_t seed);
uint64_t rb_lcg_next_u64(RbLcg *rng);
size_t rb_lcg_range(RbLcg *rng, size_t n);

/* ── RAM capacity peaks (audit) ──
   Records the largest occupancy each fixed-capacity GameState array reached;
   with RB_MEM_STATS set, one [MEM_PEAK] line per process is printed at exit.
   Called at choke points (the ability-queue drain loop). The capacity
   constants in this header are sized from these measured peaks. */
void rb_mem_note_peaks(const GameState *g);

/* ── Setup ── */
/* Rule 6 (ゲームの準備): the pre-game steps -- shuffle the main deck and place
   the energy deck (6.2.1.2-6.2.1.3), decide the first attacker (6.2.1.4), deal 6
   opening cards (6.2.1.5), mulligan (6.2.1.6) and move the top 3 energy cards to
   the energy zone (6.2.1.7). */
int  rb_game_init(GameState *g, const uint32_t *deck0, int n0,
                  const uint32_t *deck1, int n1);
/* Release every heap resource owned by a match (effect trees in the queue and
   keep-alive slots, gained abilities, snapshot/rule-log buffers, and the
   owner-keyed file-static side tables). Call BEFORE rb_game_init / rb_match_start
   when reusing a GameState for a second match; rb_game_init memsets g to zero
   and would otherwise strand every allocation above. Safe to call on a
   zero-initialised or already-destroyed GameState. The caller owns the
   GameState storage itself and must NOT reuse g after destruction until it
   has been re-initialised. */
void rb_game_destroy(GameState *g);
/* Rule 6.2.1.7: the top 3 cards of the energy deck go to the energy zone. */
void rb_setup_initial_energy(GameState *g);
void rb_player_set_energy_deck(GameState *g, int pl, const int *cards, int n);
/* Rule 7.1.2: a turn runs the 先攻通常フェイズ, the 後攻通常フェイズ and the
   ライブフェイズ in order. */
void rb_turn(GameState *g);            /* advance one full turn */
void rb_print_state(const GameState *g);

/* ── Zone helpers (operate on a player's bags) ── */
/* Rule 5.6.1: drawing moves the top of the main deck to the hand. */
int  rb_draw(GameState *g, int pl);                 /* draw 1 to hand */
/* Rule 7.5.2: the energy phase moves the top of the energy deck to the energy
   zone. */
int  rb_draw_energy(GameState *g, int pl);          /* draw 1 to energy zone */
/* Mirror Player::track_deployment (player.rs) — marks deployment so the
   area cannot be targeted for baton touch this turn. Returns whether found. */
int  rb_zone_track_deployment(GameState *g, int pl, int card_id);
int  rb_draw_cards_for_player(struct GameState *g, RbPlayer *player, int seat, uint8_t count, const char *source,
                             const char *destination, const char *card_type_filter,
                             int is_any_number, void *distinct, void *card_db, int self_target_id);
/* Faithful port of draw.rs:execute_draw_wrapper + execute_draw. Mirrors the
    resolver's draw effect (count resolution: static / dynamic / zero-special;
    target both/self/opponent; optional pay-skip gate; any_number; per_unit;
    card_type filter; source/destination routing). */
int  rb_effect_draw_card(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* Trampoline for draw.rs:execute_draw_wrapper. Calls rb_effect_draw_card. */
int  rb_execute_draw_wrapper(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* draw.rs:AbilityResolver::resolve_dynamic_count — resolves a dynamic count
   reference using the GameState transient context. */
int  rb_draw_resolve_dynamic_count(GameState *g, int actor, const AbilityEffect *e, int host_cid);
/* Ported from draw.rs:execute_select_effect — routes a `select` verb to the
    area / heart-color / C6 keep-shuffle / generic card-selection path. */
void rb_effect_select_effect(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* draw.rs:execute_select_heart_color — emit a heart-color choice (or fix the
    color when only one candidate remains). */
void rb_effect_select_heart_color(GameState *g, int actor, int count,
                                  const char **heart_colors, int n_colors, const char *target);
/* draw.rs:execute_select_number — emit a numeric choice 1..max_cost (+67). */
void rb_effect_select_number(GameState *g, int actor, AbilityEffect *e);
/* draw.rs:execute_area_select — emit an area (left/center/right) choice. */
void rb_effect_area_select(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* draw.rs:execute_both_hand_keep_shuffle_under + make_hand_selection_choice +
    move_non_selected_hand_to_deck_bottom — C6 keep-N-shuffle-rest. */
void rb_effect_both_hand_keep_shuffle_under(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_keep_shuffle_answer(GameState *g, int actor, const int *mapped, int n_mapped);
/* draw.rs:execute_draw_until_count — draw until hand reaches target_count */
void rb_effect_draw_until_count(GameState *g, int actor, AbilityEffect *e);
/* draw.rs:make_card_effect_data — build single-card effect data for resource grant */
typedef struct {
    int card_id; int amount; char color[24];
} RbEffectDataSingleCard;

typedef struct {
    int16_t card_id;
    int16_t amount;
    char *color;
} RbCardEffectItem;

typedef struct {
    int16_t card_id;
    int16_t amount;
    const char *color;
} RbCardEffectItemRef;

typedef enum {
    RB_EFFECT_DATA_HEART_OVERRIDE,
    RB_EFFECT_DATA_SINGLE_CARD,
    RB_EFFECT_DATA_MULTI_CARD,
    RB_EFFECT_DATA_ALL_CARDS,
    RB_EFFECT_DATA_SET_BLADE_COUNT,
    RB_EFFECT_DATA_SURPLUS_HEART,
    RB_EFFECT_DATA_GAIN_ABILITY
} RbEffectDataKind;

typedef struct {
    RbEffectDataKind kind;
    union {
        struct { int16_t card_id; char *color; uint8_t count; } heart_override;
        RbCardEffectItem single_card;
        struct { RbCardEffectItem *items; size_t count; } multi_card;
        struct { int16_t amount; } all_cards;
        struct { int16_t card_id; } set_blade_count;
        struct { bool is_p1; uint8_t old_value; } surplus_heart;
        struct { int16_t card_id; int16_t amount; bool is_live_total; } gain_ability;
    } value;
} RbEffectData;

RbEffectDataSingleCard rb_make_card_effect_data(int card_id, int amount, const char *color);
/* draw.rs:resolve_gain_heart_color — returns a fixed heart color idx, or -1 if a
    choice was emitted / not a heart resource. */
int  rb_resolve_gain_heart_color(GameState *g, int actor, AbilityEffect *e,
                                 const char *resource, int count,
                                 const char **heart_colors, int n_colors, int heart_selection);
void rb_shuffle(int16_t *a, int n);
int  rb_zone_of_str(const char *s, RbZone *out);    /* map zone wire name */
int  rb_member_area_to_index(const char *area);
const char *rb_member_area_to_str(int idx);

/* Main phase action execution (mirrors TurnEngine::execute_main_phase_action).
   Dispatches UseAbility → activate ability, Pass → advance phase, etc. */
int rb_execute_main_phase_action(GameState *g, int action_type, int card_id,
                                 int target_player, int target_idx, int target_zone);
/* rb_play_card and heart_color_of: DECLARATIONS REMOVED 2026-10-05.
 *
 * Both DEFINITIONS were already gone -- engine.c:1488 and engine.c:223 carry
 * full TOMBSTONEs for them dated 2026-10-04, naming them as dead globals with
 * no Rust twin. What survived was their PROTOTYPE, here, which is the exact
 * shape the C5 warning describes: a documented API whose definition no longer
 * exists, i.e. a LINK ERROR waiting for the first caller. MEASURED with
 * `bash tools/zz_nm.sh rb_play_card heart_color_of`: "NOT DEFINED in any .o"
 * across all 52 objects in the tree; `bash tools/zz_refs.sh` finds 0
 * references outside those two tombstones; and Rust has no twin of either
 * (`grep -rn 'fn heart_color_of\|fn play_card' ../engine/src` -> 0 hits;
 * Rust parses an effect's heart_color through HeartColor::from_str,
 * core/card.rs:4554, and has no play_card at all).
 *
 * heart_color_of is the sharper of the two: its removed body mapped the
 * string "b_all" to RB_HEART_ALL (index 7), while Rust's heart_color_table!
 * (core/card.rs:4460-4476) spells "b_all" as HeartColor::BAll, index 0, and
 * index 7 is All/"all". engine.c:223-262 documents the whole table skew. A
 * declaration that outlives that body is a way back to it. */
int  rb_play_member(GameState *g, int pl, int hand_idx, int stage_pos); /* to stage */
int  rb_complete_play_with_cost(GameState *g, int pl, int accept); /* answer a paused play-time alt-cost */
/* Play-time cost reduction prompt flow (phases.rs:2143-2399):
   rb_ptc_answer_target / rb_ptc_answer_select_card are the resume routes for
   the "play_time_cost_reduction" SelectTarget and the WaitStage SelectCard
   payment prompt (turn/actions/mod.rs:1099-1205). */
#define RB_PTC_PLAN_NONE            0
#define RB_PTC_PLAN_SHUFFLE_WAITROOM 1
#define RB_PTC_PLAN_WAIT_STAGE      2
int  rb_play_time_plan_get(const GameState *g, int card_id, int *kind, int *amount,
                           int *count, int *distinct_name, char *group, int group_cap);
int  rb_play_time_wait_stage_candidates(const GameState *g, int pl, int distinct_name,
                                        const char *group, int *out_slots, int max_out);
int  rb_ptc_answer_target(GameState *g, int option_index);
int  rb_ptc_answer_select_card(GameState *g, const int *indices, int n_indices);
int  rb_ptc_reenter(GameState *g);
int  rb_play_time_cost_hook(GameState *g, int pl, int card_id, int hand_idx,
                            int area, int use_baton_touch, int pair_a, int pair_b);
void rb_ptc_latch_explicit(int hand_idx, int area, int use_baton_touch,
                           int pair_a, int pair_b);
int  rb_activate_ability(GameState *g, int pl, int hand_idx);
int  rb_activate_card(GameState *g, int pl, int card_id); /* run the card's 起動 (Activate) ability: cost + effect */
int  rb_activate_card_ex(GameState *g, int pl, int card_id, int ability_index); /* ability_index < 0 = first activatable */
/* Baton-touch support (replace an occupied stage member). */
int  rb_card_arrived_this_turn(const GameState *g, int pl, int card_id);
int  rb_card_has_restriction(const GameState *g, int incoming_cid, int card_id, const char *restriction);
void rb_send_to_waitroom(GameState *g, int pl, int card_id);
/* Restriction (prohibition / cannot-activate) support. */
int  rb_card_is_cannot_active(const GameState *g, int card_id);

/* ── Triggers / phase / live / stats_pipeline ── */
int  rb_trigger_is(const char *triggers, const char *needle);
int  rb_trigger_debut(GameState *g, int pl, int card_id);
void rb_fire_debut(GameState *g, int pl, int card_id);
int  rb_trigger_live_start(GameState *g, int pl);
int  rb_is_trigger_suppressed(GameState *g, int pl, const char *trigger_name);
int  rb_trigger_live_success(GameState *g, int pl);
int  rb_should_trigger_live_success(const GameState *g, int pl);
int  rb_drain_live_success_choices(GameState *g);
int  rb_queue_trigger_abilities(GameState *g, int pl, const char *trigger);
int  rb_fire_auto(GameState *g, int pl);
int  rb_fire_all_auto(GameState *g, int pl);
int  rb_fire_auto_and_pending(GameState *g, int pl);
void rb_record_event(GameState *g, int pl, const char *trig);
int  rb_fire_recorded_auto(GameState *g, int pl);
int rb_process_current_ability(GameState *g);
int rb_process_pending_auto_abilities(GameState *g);
void rb_recalc_constants(GameState *g);
int  rb_register_gained_ability(GameState *g, int card_id, const Ability *ability);
int  rb_clear_gained_abilities_for_card(GameState *g, int card_id);
void rb_gained_store_free(GameState *g);
void rb_replacement_effects_free(GameState *g);
int  rb_remove_gained_ability(GameState *g, int card_id, int index);
int  rb_card_has_ability_trigger_for(GameState *g, int card_id, const char *trigger);
int  rb_ability_is_invalidated(const GameState *g, int card_id, const char *trigger);
int  rb_try_add_ability_invalidation(GameState *g, int card_id, const char *trigger,
                                     const char *duration);
int  rb_card_num_gained_abilities(const GameState *g, int card_id);
const Ability *rb_card_gained_ability(const GameState *g, int card_id, int index);

/* Condition-scalar / group-filter readers used by the constant scans. Both   live in src/core/game_state_abilities.c and are declared here so the
   under-card constant pass in src/turn/triggers.c reads the same fields the
   TAS scan does. `rb_condition_tree_group_names` mirrors
   abilities.rs::condition_tree_group_names — the first non-empty group filter
   anywhere in the condition tree, `group_names` arriving as a string ARRAY. */
const char *rb_cond_get_str(const Condition *c, const char *key);
int  rb_condition_tree_group_names(const Condition *c, const char **out, int max);

/* Gained-aware (card_id, ability_idx) resolution. Printed index below
   RB_GAINED_ABILITY_INDEX_BASE, gained index at or above it. `out` is a
   caller-owned Ability (release with rb_free_ability). The queue processor
   (src/ability/ability_queue.c) must use this, not rb_decode_card_ability,
   or a queued GAINED ability silently resolves to nothing. */
int  rb_resolve_card_ability_at(const GameState *g, int card_id, int ability_idx,
                                Ability *out);
void rb_check_expired_effects(GameState *g, int which);
void rb_advance_phase(GameState *g);

/* rb_rules_clear_turn_state is DEFINED in src/ability/effects/rules.c:2500
 * and CALLED from src/turn/phase.c:753 in the turn rollover, right beside the
 * GameState-side folds of the same three Rust per-turn sets.
 *
 * The prototype lived mid-function inside phase.c and, before the body
 * existed, inside a COMMENT block in both phase.c and live.c -- so the
 * symbol once had two declarations, no definition, and no caller, while the
 * checklist still read `[x]`. The definition now exists, so this is the
 * single declaration and phase.c's local one is redundant.
 *
 * What it clears, against Rust turn/phases.rs:313-317:
 *   :314 turn_limited_abilities_used.clear()
 *        no clear needed -- the C use-limit table is keyed by turn
 *        (ability_queue.c:1258/1267/1282 test q->use_turn != cur_turn),
 *        which is the same guarantee the explicit clear buys Rust.
 *   :315 cannot_activate_members.clear()  -> cannot_activate_members[2] = 0
 *   :316 cannot_live_players.clear()
 *        NOT cleared here, by design: the flag carries a turn stamp
 *        (rules.c:2432-2433 write cannot_live_turn) and its only reader
 *        (rb_rules_cannot_live_player, rules.c:2445) returns 0 when the
 *        stamp is stale. A stamp is what BOTH Rust clear sites produce.
 *   :317 wait_immune_members.clear()      -> n_wait_immune = 0
 * The GameState-side members of the same sets (player_cannot_activate[2],
 * n_cannot_active_cards, n_prohibition_effects) are cleared by phase.c
 * itself, on either side of the call. */
void rb_rules_clear_turn_state(GameState *g);
/* Preserve C's rules-side wait-immunity ledgers across a full GameState reset
 * (trace_replay's fixture SYNC import), mirroring Rust's GameState-resident
 * wait_immune_members / constant_wait_immune_members. The `owner_pl` slots of
 * the save array carry bit 0x100 for the constant half. */
int  rb_rules_wait_immune_save(const GameState *g, int *member_ids, int *owner_pl, int cap);
void rb_rules_wait_immune_restore(GameState *g, const int *member_ids, const int *owner_pl, int n);

/* Trace-replay import helper: seed `mods.constant_cost` from the stage/hand
   常時 modify_cost scan of an imported board, without touching committed
   `mods.cost`. Needed because canonical M lines import absolute totals while
   rb_recalc_constants() withdraws `constant_cost` before reapplying its scan. */
void rb_seed_constant_cost_ledger(GameState *g);

/* The two readers this clear exists for. They are declared HERE for the
 * first time: both were defined in rules.c (rb_rules_cannot_activate_player
 * at :2451, rb_rules_cannot_live_player at :2441) and called from
 * src/turn/live.c and src/turn/triggers.c, which each had to spell the
 * prototype out locally -- so a caller in any other file, including a
 * test, would get an implicit int() declaration and, at
 * -Wimplicit-function-declaration, no argument checking at all. Same
 * defect class as the rb_gsc_* prototypes above.
 *
 * Both consult a TURN STAMP and return 0 when the stamp is stale, which is
 * what makes rb_rules_clear_turn_state's omission of cannot_live_players
 * correct: the rollover produces the same observable result as Rust's
 * explicit `cannot_live_players.clear()`.
 */
int  rb_rules_cannot_activate_player(GameState *g, int pl);
int  rb_rules_cannot_live_player(GameState *g, int pl);

/* ── check_timing + integrity checks (engine/src/turn/actions.rs:check_timing) ── */
/* Rule 9.5.1/9.5.3: the check timing runs rule processes first, then standby
   auto abilities (9.5.3.1-9.5.3.3). */
void rb_check_timing(GameState *g);
/* Rule 10.3.1: 3+ cards in the success live zone win the game. */
void rb_check_victory_condition(GameState *g);
/* Rule 10.5.1: non-live face-up cards in the live zone go to the waitroom. */
void rb_check_invalid_live_cards(GameState *g, int is_p1);
/* Rule 10.5.2: non-energy cards in the energy zone go to the waitroom. */
void rb_check_invalid_energy_cards(GameState *g, int pl);
/* Rule 10.5.3-10.5.4: orphaned under-cards are recycled (member -> waitroom,
   energy -> energy deck). */
void rb_check_orphaned_under_cards(GameState *g, int pl);
/* Rule 10.6.1: cards left in the resolution zone go to their owner's
   waitroom. */
void rb_check_invalid_resolution_zone(GameState *g);
/* Rule 12.1: an infinite loop; 12.1.1.2 forbids repeating the loop action and
   12.1.1.3 ends the game in a draw when it cannot be stopped. */
int  rb_check_permanent_loop(GameState *g);
/* Rule 10.2: refresh -- the waitroom is shuffled under the main deck when the
   deck is empty (10.2.2.1), even mid-effect (10.2.1). */
/* QA Q53/Q85/Q86/Q100/Q101/Q104/Q122: look/mill/draw procedures continue across
   the refresh; yell reveals not yet in the waitroom are not shuffled back. */
void rb_player_refresh(GameState *g, int pl);

/* ── Card classification (mirrors Rust Card::is_live / is_energy) ── */
int rb_card_is_live(int card_id);
int rb_card_is_energy(int card_id);
int rb_card_is_member(int card_id);

/* ── Card string/classification helpers (mirror engine/src/core/card.rs) ── */
int  rb_card_type_from_str(const char *s);   /* "member_card"→0, "live_card"→1,
                                                 "energy_card"→2, else -1 */
const char *rb_card_type_str(int t);         /* inverse of rb_card_type_from_str */
void rb_card_normalize_no(const char *src, char *out, size_t out_sz);   /* CardDatabase::normalize_card_no */
void rb_card_normalize_name(const char *src, char *out, size_t out_sz); /* CardDatabase::normalize_name */
void rb_map_series_to_group(const char *series, char *out, size_t out_sz); /* map_series_to_group */
int  rb_card_equivalent_rarity(const char *rarity, char *out, size_t out_sz);

/* ── Card impl methods (mirror engine/src/core/card.rs Card impl block) ── */
/* Q149/Q172 for rb_card_total_hearts: basic member hearts plus ability-granted
   hearts, never yell blade hearts. */
int rb_card_total_hearts(const Card *c);
int rb_card_has_blade_heart(const Card *c);
int rb_card_has_blade_heart_strict(const Card *c);
int rb_card_has_score_icon(const Card *c);
int rb_card_has_all_blade(const Card *c);
int rb_card_get_score(const Card *c);
const char *rb_effect_exclude_heart_colors_any(const AbilityEffect *e);
const char *rb_effect_heart_colors_any(const AbilityEffect *e);
const char *rb_effect_per_unit_heart_colors_any(const AbilityEffect *e);
int rb_effect_options_any(const AbilityEffect *e, const AbilityEffect **out, int max);
int rb_effect_repeat_limit_any(const AbilityEffect *e);
const char *rb_effect_destination_any(const AbilityEffect *e);
int rb_effect_is_under_self(const AbilityEffect *e);
const char *rb_effect_action_by_any(const AbilityEffect *e);
const char *rb_effect_action_by(const AbilityEffect *e);
const char *rb_effect_picker_any(const AbilityEffect *e);
int rb_effect_non_stackable_any(const AbilityEffect *e, int *out);
int rb_card_need_heart_satisfied(const Card *c, const int *need, const int *provided);
/* Rule 2.11.3 / 8.3.16.1: a needed-heart set is satisfied when every
   non-colourless note has at least that many hearts of its colour and the total
   hearts are at least the sum of the notes. */
int  rb_check_heart_requirement(const int *need, const int *provided);
/* Rule 8.4.2: the live total score is the sum of the live cards' scores, +1
   per yell icon (8.4.2.1). */
int  rb_live_calculate_score(const GameState *g, int pl, int cheer_blade_heart_count,
                              const int *stage_hearts, int constant_total_score_bonus);


/* HeartColor — mirrors engine/src/core/card.rs HeartColor enum + impl */
int rb_heart_color_index(int color);
static inline int rb_heart_index(int color) { return rb_heart_color_index(color); }
int rb_heart_color_from_index(int i);
const char *rb_heart_color_short_label(int color);
const char *rb_heart_color_as_str(int color);
RbHeartColor rb_parse_heart_color(const char *s);

/* ── CardDatabase methods ──────────────────────────────────────────────── */

/* ── card.rs enum string classification helpers ──
   Mirror the Rust `as_str` / `from_str` impls on the enums defined in
   engine/src/core/card.rs. The int encodings follow the Rust enum discriminant
   order (Active=0/Wait=1; Self=0/Opponent=1; HasBladeHeart=0/HasScoreIcon=1/
   HasAllBlade=2; Score=0/Cost=1/Count=2/Equality=3/EnergyRelative=4;
   NoAbility=0/HasAbility=1/HasAbilityType=2/NoAbilityType=3; Self=0/Opponent=1/
   Both=2/Either=3; MemberCard=0/LiveCard=1/EnergyCard=2; Stage=0/Hand=1/…
   DeckTop=3/Discard=4/EnergyZone=5/LiveCardZone=6/SuccessLiveZone=7/
   UnderMember=8/RevealedCards=9). */
const char *rb_card_state_str(int s);          /* CardState */
int         rb_card_state_from_str(const char *s);
const char *rb_comparison_target_str(int s);   /* ComparisonTarget */
int         rb_comparison_target_from_str(const char *s);
const char *rb_card_property_str(int s);       /* CardProperty */
int         rb_card_property_from_str(const char *s);
const char *rb_placement_order_str(int s);     /* PlacementOrder (any_order) */
const char *rb_distinct_type_str(int s);       /* DistinctType */
const char *rb_comparison_type_str(int s);     /* ComparisonType */
int         rb_comparison_type_from_str(const char *s);
const char *rb_ability_filter_str(int s);      /* AbilityFilter */
int         rb_ability_filter_from_str(const char *s);
const char *rb_condition_target_str(int s);    /* ConditionTarget */
const char *rb_condition_card_type_str(int s); /* ConditionCardType */
int         rb_condition_card_type_from_str(const char *s);
const char *rb_location_str(int s);            /* Location */
/* Free functions mirroring card.rs parse_operator / parse_operation.
   Return the Rust enum discriminant, or -1 for an unknown string. */
int rb_parse_operator(const char *s);
int rb_parse_operation(const char *s);
/* Mirror DistinctInfo::is_distinct — string-form branch (the flat C decode
   stores `distinct` as a string; the Boolean branch is not represented). */
int rb_distinct_info_is_distinct(const char *s);

int rb_need_satisfied(const int base_need[8], const int provided[8], int card_id, const RbMods *mods);
void rb_member_original_hearts(const RbMods *mods, int card_id, int out[8]);
void rb_apply_additive_heart_mods(int hearts[8], const RbModifierEntry *mods);
void rb_effective_blade_parts(RbModifierEntry entry, int printed_blade, int *base, int *additive);
void rb_member_heart_detail(const RbMods *mods, int card_id, uint8_t base_arr[8], uint8_t bonus_arr[8]);
int  rb_effective_blade(int card_id, RbModifierEntry entry);

void rb_calc_stage_hearts(const GameState *g, int pl, int out[8]);
void rb_stage_hearts_pipeline(const GameState *g, int pl, int out[8]);
void rb_effective_need_heart(const GameState *g, int live_cid, int out[8]);
/* Rule 8.3: yell (8.3.11), blade-heart check (8.3.13), heart total (8.3.15)
   and the per-live needed-heart check (8.3.16) that decides success (8.3.17). */
int  rb_perform_live(GameState *g, int pl);
int  rb_backtrack_allocate(const int pool[8], const int card_needs[8], int n_cards,
                           int *out_allocs, int max_allocs);
int  rb_card_ok_with_wildcard(const int filled[8], const int need[8]);
void rb_apply_deferred_reyell(GameState *g);
/* Rule 8.4: live scores (8.4.2), winner determination (8.4.6) and the
   success-zone move (8.4.7) that can flip first attacker (8.4.13). */
void rb_execute_live_victory_determination(GameState *g);
void rb_move_live_to_success_and_handle_wins(GameState *g);
void rb_handle_live_success_choice(GameState *g, int pl, int selected_index);
void rb_process_player_live_result(GameState *g, int pl, int won, int must_skip, int place_idx);
/* ── live.rs standalone helpers (ported) ── */
/* Mirror live.rs::blade_color_to_heart: map a set_blade_type blade color to the
    heart color its icons become (colored 1..6 → same index; All → icon_all idx 7).
    NB: pink (blade_type -1/none) is never passed here — it stays pink at the call site. */
int  rb_blade_color_to_heart(int bc);
/* Mirror live.rs::TurnEngine::score_delta_since: total of (current - prev) score
    modifiers across the given zone cards (cid-indexed parallel arrays of size
    RB_MAX_CARD_IDS; missing entries default to 0, mirroring HashMap get-or-default). */
int  rb_score_delta_since(const int16_t *current, const RbSparseI16 *prev, const int16_t *zone_cards, int n);
/* Mirror live.rs::TurnEngine::compute_pregame_scores: compute each player's live
    score from current stage hearts + granted hearts, folding in p1/p2 extra deltas
    (e.g. LiveSuccess-triggered score grants). Uses the shared allocation/verdict path. */
void rb_compute_pregame_scores(const GameState *g, int p1_extra, int p2_extra,
                               int *p1_score, int *p2_score);
/* ── live.rs verdict/surplus helpers (ported) ── */
/* Mirror live.rs::populate_live_verdicts (operates on the snapshot filled by
    allocate_and_verdict — recomputes each live's pass/fail with the same
    acceptance rules as rb_allocations_pass). */
void rb_populate_live_verdicts(GameState *g);
/* Mirror live.rs::finalize_snapshot_fields — fill each snapshot's total_score /
    success flag from the victory determination result. */
void rb_finalize_snapshot_fields(GameState *g, int p1_won, int p2_won,
                                 int p1_score, int p2_score);
/* Mirror live.rs::compute_surplus_and_flags — per-color surplus into each
    snapshot and the GameState no-excess / surplus-count flags. */
/* QA Q142/Q259: surplus exists only for successful lives; required hearts are
   judged only at live-success timing. */
void rb_compute_surplus_and_flags(GameState *g, int p1_won, int p2_won);
/* Effects  Everb handlers */
void rb_effect_move_cards(GameState *g, int actor, AbilityEffect *e);
/* Mirror move_cards.rs::move_from_under_member — pull cards out of a member's
    under_cards and place them into dst. validate(card_id) must return nonzero for
    the card to be moved (NULL = accept all). Returns count moved, or -1 on a
    missing/invalid index. */
int  rb_move_from_under_member(GameState *g, int actor, const int *indices, int n_indices,
                                int (*validate)(int), const char *dst, const char *target);
/* Mirror move_cards.rs::execute_selected_energy_zone_cards — mark the energy-zone
    cards at the given indices as "wait" (clearing their modifiers) and decrement the
    player's active energy count by the marked count. */
void rb_effect_selected_energy_zone_cards(GameState *g, int actor, const int *indices, int n_indices);
/* Mirror move_cards.rs::drain_under_cards_to_energy_zone — route every card
    tucked under the given stage member to the energy zone (if it is an energy
    card, marked wait) or the waitroom. Returns the number of cards moved. */
int  rb_drain_under_cards_to_energy_zone(GameState *g, const char *target, int stage_idx);
void rb_effect_gain_surplus_heart(GameState *g, int actor, const AbilityEffect *e);
/* Mirror cost.rs::handle_pay_cost_all_discard — "may discard your whole hand" cost. */
int  rb_effect_pay_cost_all_discard(GameState *g, int actor, const AbilityEffect *e);
void rb_effect_look_at(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal_per_group(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal_until_live_card(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal_until_chosen_card(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal_until_target(GameState *g, int actor, AbilityEffect *e);
void rb_effect_select(GameState *g, int actor, AbilityEffect *e);
void rb_effect_select_cards(GameState *g, int actor, AbilityEffect *e);
void rb_effect_look_and_select(GameState *g, int actor, AbilityEffect *e);
int  rb_looked_at_pool(const GameState *g, int pl, int *out_ids, int max);
void rb_gain_ability(GameState *g, int actor, AbilityEffect *e);
void rb_gain_ability_from_source(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* ⛔ 2026-10-04, CORRECTED 2026-10-05: four declarations with no definition
 * were deleted from this header - rb_invalidate_ability,
 * rb_activate_ability_effect, rb_effect_modify_hearts, rb_cost_clear_deferred.
 * Their bodies were deleted on 2026-10-02 and the prototypes outlived them, so
 * any caller was a LINK ERROR surfacing as a linker complaint in unrelated
 * code. Do NOT re-add without reading CENSUS_wiring.md. A prototype with no
 * definition is worse than neither.
 *
 * ⚠️ THIS NOTE WAS FALSE AS WRITTEN. It also claimed
 * rb_execute_effect_via_registry and rb_translated_execute_custom_effect had
 * been deleted; both prototypes were still present and both are undefined
 * (52 .o scanned with `nm --defined-only`: zero definitions). They were
 * actually deleted 2026-10-05 -- see the note at their former line.
 *
 * ⚠️ AND IT OVERCLAIMED: rb_invalidate_ability, rb_activate_ability_effect and
 * rb_effect_modify_hearts are NOT deleted. They are still declared, still
 * undefined, and still landmines. Their declarations were out of scope for the
 * 2026-10-05 change and remain open.
 *
 * (rb_load_rom is NOT one of these: its declaration is correctly
 * wrapped in the same #ifdef RB_ROM_STRINGS as its definition.) */
void rb_suppress_ability_trigger(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_tick_gained(GameState *g);
int  card_matches_card_type_filter(int card_idx, const char *filter);
void rb_emit_choice(GameState *g, int actor, RbChoiceKind kind,
                    const char *zone, const char *card_type,
                    int count, int allow_skip, const char *target);
void rb_effect_change_state(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_position_change(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_rotation(GameState *g, int actor, AbilityEffect *e);
void rb_effect_modify_cost(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_cost(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_blade_type(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_blade_count(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_heart_type(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_heart_copy_from_under(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_card_identity(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_card_identity_all_regions(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_reduce_live_card_set_limit(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_specify_heart_color(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_set_cost_to_use(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_all_blade_timing(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_activation_cost(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_grant_blade_heart(GameState *g, int actor, AbilityEffect *e, int host_cid);
void rb_effect_transform_heart_colors(GameState *g, int actor, AbilityEffect *e, int host_cid);
/* rb_effect_modify_hearts: declaration DELETED 2026-10-04 (body gone since
   2026-10-02). See the block note above rb_suppress_ability_trigger. */
void rb_effect_energy_placement(GameState *g, int actor, AbilityEffect *e);
void rb_effect_energy_state_change(GameState *g, int actor, AbilityEffect *e);
/* Same as rb_effect_energy_state_change with the RESOLVED count supplied by the
   caller (change_state.rs:516-517 feeds the per-unit count into
   execute_energy_state_change, energy.rs:81 `count`). The 3-arg form keeps
   reading effect.count for the callers that have no per-unit step. */
/* QA Q167: resolve as much as possible when fewer state-matching candidates
   than requested exist. */
void rb_effect_energy_state_change_count(GameState *g, int actor, AbilityEffect *e, int count);
RbAbilityInvalidation *rb_ability_invalidation_new(GameState *g);
void rb_ability_invalidations_free(GameState *g);
RbTempEffect *rb_temp_effect_new(GameState *g);
void rb_temp_effects_free(GameState *g);
RbDelayedGainedEffect *rb_delayed_gained_new(GameState *g);
void rb_delayed_gained_free(GameState *g);
int rb_push_temporary_effect(GameState *g, int card_id, int dur, int blade,
                             int score, int cost, const int *heart,
                             const int *need_heart);
int  rb_execute_modify_score(GameState *g, int actor, AbilityEffect *e);
int  rb_execute_modify_required_hearts(GameState *g, int actor, AbilityEffect *e);
void rb_execute_modify_required_hearts_standard(GameState *g, int actor,
        const char *operation, int value, const char **heart_colors, int n_colors,
        const char *target, const char *effect_text);
int  rb_execute_modify_yell_count(GameState *g, int actor, AbilityEffect *e);
int  rb_execute_modify_limit(GameState *g, int actor, AbilityEffect *e);
int  rb_execute_modify_required_hearts_success(GameState *g, int actor, AbilityEffect *e);
void rb_log_set_enabled(int enabled);
int  rb_log_buffer_len(void);
void rb_log_clear_verdicts(void);

/* ── AbilityLogItem verdict buffer (engine/src/ability/log.rs) ──
   Mirrors the Rust AbilityLogItem tagged enum. Each entry is a RbAbilityLogItem
   with a kind discriminator and a union of the three variant payloads.
   Condition children are a heap-allocated array (mirrors Vec<AbilityLogItem>);
   use rb_log_free_item to release a drained item. */
#define RB_LOG_MAX_CHILDREN 8

typedef struct RbAbilityLogItem RbAbilityLogItem;

#define RB_LOG_KIND_CONDITION 0
#define RB_LOG_KIND_COST      1
#define RB_LOG_KIND_EFFECT    2

struct RbAbilityLogItem {
    int kind;
    union {
        struct {
            char *text;
            char *condition_type;
            char *expectation;
            char *actual;
            int passed;
            int n_children;
            RbAbilityLogItem *children;
        } condition;
        struct {
            char *text;
            char *expectation;
            char *actual;
            int passed;
            int optional;
        } cost;
        struct {
            char *text;
            char *action;
            char *details;
        } effect;
    } as;
};

typedef RbAbilityLogItem RbLogItem; /* backward-compatible alias */

int  rb_log_drain_verdicts(RbAbilityLogItem *out, int max);
/* log.rs: drain only the entries appended at/after `start_index` — a snapshot of
   rb_log_buffer_len() taken before a resolution began. Declared once here so
   resolver.c and the log tests stop hand-declaring it locally (resolver.c once
   carried a wrong one-arg prototype that would have linked against garbage). */
int  rb_log_drain_verdicts_since(int start_index, RbAbilityLogItem *out, int max);

/* Variant-specific push helpers (mirrors AbilityLogItem variants + children). */
#if !RB_FEAT_RULE_LOG
#define rb_log_push_verdict(t, k, p)                  ((void)0)
#define rb_log_push_verdict_condition(t, ct, e, a, p) ((void)0)
#define rb_log_push_verdict_cost(t, e, a, p, o)       ((void)0)
#define rb_log_push_verdict_effect(t, a, d)           ((void)0)
#define rb_log_push_verdict_child(pi, ch)             ((void)0)
#define rb_log_push_verdict_item(it)                  ((void)0)
#else
void rb_log_push_verdict(const char *text, const char *kind, int passed);
void rb_log_push_verdict_condition(const char *text, const char *condition_type,
                                   const char *expectation, const char *actual,
                                   int passed);
void rb_log_push_verdict_cost(const char *text, const char *expectation,
                              const char *actual, int passed, int optional);
void rb_log_push_verdict_effect(const char *text, const char *action, const char *details);
void rb_log_push_verdict_child(int parent_index, const RbAbilityLogItem *child);
void rb_log_push_verdict_item(const RbAbilityLogItem *item);
#endif

/* Deep-free a drained item (release children heap array). */
void rb_log_free_item(RbAbilityLogItem *item);

/* ── Ability tracing (engine/src/ability/debug.rs: ABILITY_DEBUG) ──
   Mirrors the Rust `ABILITY_DEBUG` atomic gate: diagnostic traces are compiled
   in permanently (they are part of the engine, per AGENTS.md) but only print
   when tracing is switched on, so a full suite run stays quiet. */
#if !RB_FEAT_RULE_LOG
static inline int  rb_ability_debug_enabled(void) { return 0; }
static inline void rb_ability_debug_set(int enabled) { (void)enabled; }
#else
int  rb_ability_debug_enabled(void);
void rb_ability_debug_set(int enabled);
#endif

/* ── AbDebug buffered tracer (engine/src/ability/debug.rs: AbDebug) ──
   Per-resolution debug helper that buffers formatted trace lines and flushes
   them to the rule log or structured log. Mirrors Rust AbDebug::p / ability /
   condition / cost_pay / effect + flush helpers. */
/* Complete, not opaque. Rust's AbDebug is a STACK LOCAL passed by &mut
 * (debug.rs:126-133), so callers declare one by value — condition.c does
 * `RbAbDebug dbg;` in three places. An opaque forward declaration makes those
 * declarations fail with "storage size isn't known". */
typedef struct RbAbDebug { int indent; } RbAbDebug;
#if !RB_FEAT_RULE_LOG
#define rb_abdebug_init(d)                          ((void)(d))
#define rb_abdebug_p(d, tag, msg)                   ((void)0)
#define rb_abdebug_flush_to_rule_log(d)             ((void)0)
#define rb_abdebug_flush_to_structured_log(d)       ((void)0)
#define rb_abdebug_ability(d, cn, cno, cid, ab)     ((void)0)
#define rb_abdebug_condition(d, c, act, thr, pass)  ((void)0)
#define rb_abdebug_cost_pay(d, cost, ok)            ((void)0)
#define rb_abdebug_effect(d, eff)                   ((void)0)
#else
void rb_abdebug_init(RbAbDebug *d);
void rb_abdebug_p(RbAbDebug *d, const char *tag, const char *msg);
void rb_abdebug_flush_to_rule_log(RbAbDebug *d);
void rb_abdebug_flush_to_structured_log(RbAbDebug *d);
void rb_abdebug_ability(RbAbDebug *d, const char *card_name, const char *card_no,
                        const char *card_id, const Ability *ability);
void rb_abdebug_condition(RbAbDebug *d, const Condition *cond, int actual,
                          int threshold, int passed);
void rb_abdebug_cost_pay(RbAbDebug *d, const AbilityEffect *cost, int ok);
void rb_abdebug_effect(RbAbDebug *d, const AbilityEffect *effect);
#endif

/* ── Dynamic count resolution (engine/src/ability/dynamic_count.rs) ── */
int  rb_resolve_dynamic_count(const struct GameState *g, int owner, int host_cid,
                               const char *reference, const char *base_reference,
                               const char *count_type, const char *calculation,
                               int calculation_value, int owner_on_p1,
                               const int *moved, int n_moved,
                                const int *selected, int n_selected,
                                int last_draw_count);
/* Resolve an effect's count: static `count`, or (if -1) decode the DynamicCount
   params stored as extra_kv and call rb_resolve_dynamic_count. */
int rb_effect_count(const GameState *g, int actor, int host_cid, const AbilityEffect *e,
                     int last_draw_count);
int rb_effect_has_dynamic_count(const AbilityEffect *e);

/* ── Shared card/zone/comparison helpers (engine/src/ability/util.rs) ── */
int  rb_compare_counts(const char *operator, int actual, int expected);
/* Decode a heart_color from an effect's extra fields (engine.c). */
int  rb_card_matches_type(int card_id, const char *filter);
/* util.rs helpers (effect-field readers / target resolution / cost-threshold) */
int  rb_heart_gain_per_entry(int total, int n_colors);
int  rb_is_all_heart_type(const AbilityEffect *e);
const char *rb_constant_per_unit_zone(const AbilityEffect *e);
int  rb_target_player_index(const char *target, const char *master);
const char *rb_target_player_label(const char *target, const char *master);
int  rb_activation_position_index(const char *p);
int  rb_cost_threshold_met(const Card *card, const AbilityEffect *e);
int  rb_card_matches_cost_limit(int card_id, int cost_limit, const char *comparison);
int  rb_card_matches_heart_colors(int card_id, const char **heart_colors, int n);
int  rb_card_matches_all_heart_colors(int card_id, const char **heart_colors, int n);
int  rb_card_matches_name_fragments(int card_id, const char **fragments, int n);
int  rb_card_matches_characters(int card_id, const char **names, int n);
int  rb_stage_position_index(const char *pos);
int  rb_count_in_zone(const GameState *g, int pl, const char *zone);
int  rb_remove_card_from_zone(GameState *g, int pl, int card_id, const char *zone);
int  rb_place_card_in_zone(GameState *g, int pl, int card_id, const char *zone, int vacated_area);
int  rb_move_card(GameState *g, int pl, int card_id, const char *src, const char *dst, int vacated_area);
int  rb_move_cards(GameState *g, int pl, const int *card_ids, int n, const char *src, const char *dst, int vacated_area);
int  rb_resolve_indices_to_ids(const GameState *g, int pl, const char *zone, const int *indices, int n_idx, int *out);
/* card_property predicates (card.rs::has_blade_heart/has_score_icon/has_all_blade) */
int  rb_orientation_matches_state(const char *orientation, const char *state);
int  rb_card_matches_group_str(int card_id, const char *group_name);
/* Card::unit per card_binary.rs:175-182 — THE canonical unit accessor.
   cards.json carries `unit` on 2,198 of 2,639 cards (0xFFFF in cards.bin marks
   the 441 with no unit), and it is what the 『X』 names in group_names /
   exclude_group_names / counted_by actually name. Use this, never a bare
   rb_card_string(card->unit_idx), which silently yields "" for both "absent"
   and "index 0xFFFF". Returns "" when the card has no unit. */
const char *rb_card_unit_name(int card_id);
/* Card::group per card_binary.rs:153-174. The blob's group string is empty for
   every record, so this derives the group from the series like Rust does.
   Use this, never rb_card_string(card->group_idx), which resolves to "". */
const char *rb_card_group_name(int card_id);
const char *rb_card_series_to_group(const char *series);
int  rb_card_matches_any_group(int card_id, const char **groups, int n);
int  rb_card_matches_name_constraint(int card_id, const char *name_constraint);
void rb_set_card_identity(int cid, const char *name);
int  rb_card_matches_identity_str(int card_id, const char *group_name);
int  rb_card_at_position(const struct GameState *g, int pl, const char *pos);
int  rb_pos_to_area(const char *pos);
int  rb_zone_cards(const struct GameState *g, int pl, const char *zone,
                   int *out_ids, int max);
/* Rust transport.rs:186-265 remove_one_from_physical_zones / locate_card:
   canonical physical-zone queries shared by every transfer primitive. */
int  rb_card_in_any_physical_zone(const struct GameState *g, int card_id);
int  rb_remove_card_from_physical_zones(GameState *g, int card_id,
                                        int include_deck_and_hand);
/* Canonical revealed-pool mutations (Rust push_revealed_card / remove_revealed_at
   / remove_revealed_card / remove_revealed_card_all / clear_revealed_cards).
   Every push, splice and clear must go through these so revealed_cards[] and
   revealed_kind[] stay index-aligned. */
void rb_revealed_push(GameState *g, int card_id, int kind);
void rb_revealed_push_owner(GameState *g, int card_id, int kind, int owner);
int  rb_revealed_owner_at(const GameState *g, int idx);
void rb_revealed_owner_save(struct GameState *g, signed char *dst, int n);
void rb_revealed_owner_restore(struct GameState *g, const signed char *src, int n);
void rb_materialize_limbo_revealed(GameState *g);
int  rb_revealed_kind_at(const GameState *g, int idx);
int  rb_revealed_is_yell_at(const GameState *g, int idx);
int  rb_revealed_remove_at(GameState *g, int idx);
void rb_revealed_remove(GameState *g, int card_id);
void rb_revealed_remove_all(GameState *g, int card_id);
void rb_clear_revealed_cards(GameState *g);
/* Rust Player::refresh() sets `deck_refresh_pending_event` (player.rs:799);
   GameState::collect_pending_player_events (event_bus.rs:65-76) harvests it at
   the next flush and calls prune_yell_reveals_after_deck_refresh (event_bus.rs:
   83-124), dropping stale yell/reyell entries for cards that are now back in
   main_deck. GameState-owned flags (g->deck_refresh_pending). */
void rb_deck_refresh_mark_pending(struct GameState *g, int seat);
void rb_deck_refresh_pending_reset(struct GameState *g);
int  rb_deck_refresh_take_pending(struct GameState *g, int seat);
void rb_prune_yell_reveals_after_deck_refresh(GameState *g, int seat);
/* Harvest Player::refresh pending flags: prune stale yell reveals and dispatch
   the pure-push DeckRefreshed event watchers (event_bus.rs:65-76, :256-391).
   Returns the number of watcher entries enqueued. */
int  rb_collect_pending_player_events(GameState *g);
int  rb_dispatch_deck_refreshed(GameState *g, int owner_seat);
int  rb_get_selection_indices(const int *cards, int n, const char *card_type,
                              const char *group, int self_target_only,
                              int activating_card, int *out_idxs, int max);
int  rb_classify_selection(const int *indices, int n, int count, int is_all);
int  rb_resolve_selection(const int *cards, int n, const char *card_type,
                          const char *group, int count, int is_all,
                          int self_target_only, int activating_card);
int  rb_zone_remove_at_indices(GameState *g, int pl, const char *zone,
                                const int *indices, int n_indices);
int  rb_stage_first_empty(const int16_t stage[RB_STAGE_SIZE]);

/* ── MemberArea wire helpers (engine/src/core/zones.rs:MemberArea) ── */
uint8_t rb_member_area_to_tag(int idx);    /* 0→1,1→2,2→3; 0 if invalid */
int     rb_member_area_from_tag(uint8_t tag); /* 1→0,2→1,3→2; -1 if invalid */

#define RB_MAX_MATCH_OUT 512

#ifdef RB_PROFILE_TIGHT
#define RB_CF_STR_S     32
#define RB_CF_STR_M     28
#define RB_CF_CHAR_BUF  96
#define RB_CF_HEART_STR 12
#define RB_CF_TRIG_STR  20
#define RB_CF_OR_CNT    2
#define RB_CF_OR_STR    96
#define RB_CF_PROP_STR  24
#else
#define RB_CF_STR_S     64
#define RB_CF_STR_M     64
#define RB_CF_CHAR_BUF  256
#define RB_CF_HEART_STR 24
#define RB_CF_TRIG_STR  32
#define RB_CF_OR_CNT    4
#define RB_CF_OR_STR    192
#define RB_CF_PROP_STR  64
#endif

/* Filter struct for matching_ids / constant_per_unit_units (mirrors CardFilter).
   Only the fields needed by the C port are represented; None/unspecified = match anything. */
typedef struct {
    char  card_type[32];
    char  group[RB_CF_STR_S];
    int   has_group;
    int   cost_limit;
    char  cost_op[8];
    int   has_cost_limit;
    char  characters[RB_CF_CHAR_BUF];
    int   has_characters;
    char  exclude_characters[RB_CF_CHAR_BUF];
    int   has_exclude_characters;
    char  heart_colors[8][RB_CF_HEART_STR];
    int   n_heart_colors;
    int   require_all_heart_colors;
    int   heart_color_count;
    int   need_heart_total;
    char  need_heart_operator[8];
    char  need_heart_color[RB_CF_HEART_STR];
    int   has_need_heart_total;
    char  name_fragments[8][RB_CF_STR_M];
    int   n_name_fragments;
    int   original_blade_limit;
    char  original_blade_op[8];
    int   has_original_blade;
    char  ability_filter[32];
    char  ability_filter_triggers[8][RB_CF_TRIG_STR];
    int   n_ability_filter_triggers;
    int   negation;
    int   exclude_self_id;
    int   has_exclude_self;
    int   cost_total;
    char  cost_total_op[8];
    int   has_cost_total;
    int   cost_values[16];
    int   n_cost_values;
    int   distinct;
    int   blade_limit;
    char  blade_op[8];
    int   has_blade_limit;
    int   has_filter;
    /* ── Fields Rust's CardFilter carries and the C filter had NO home for ──────
     * The `or_ability_filters` extra IS decoded (vm.c stringifies the
     * array-of-OBJVAR into JSON), but there was nowhere to put the branches, so
     * every caller going through rb_effect_filter_subset + rb_matching_* silently
     * DROPPED the OR-ability filter. `has_filter`'s corresponding Rust term
     * (util.rs:1443) was therefore unreachable.
     * `card_property` had the same problem: score.rs:358-360's explicit
     * `target_filter.card_property = None` reset was satisfied only ACCIDENTALLY,
     * because there was no member to set.
     * These land so the one true filter builder can carry them; look.c, score.c
     * and move.c each hand-roll a partial build of exactly these and should be
     * reduced to a call once populated. */
    char  or_ability_filters[RB_CF_OR_CNT][RB_CF_OR_STR];
    int   n_or_ability_filters;
    char  card_property[RB_CF_PROP_STR];
    /* ── CardFilter carriers Rust has and C had NO member for ─────────────────
     * util.rs READS all six (has_filter at :1459-1498, the matching terms at
     * :1518/:1531/:1744/:1790) and card_filter_from_effect CANNOT populate them
     * without these. Until they exist the producer half would be dead code.
     * Keys are all present in the live abilities_strings.bin.
     *   original_heart_total / _operator   util.rs:1441-1443, fed :1906-1907
     *   exclude_group_names                 util.rs:1460, :1531-1537
     *   cost_limit_min / cost_limit_max    util.rs:1462-1463, :1744/:1749
     *   groups (the WHOLE list, vs `group` which is only .first())
     *                                      util.rs:1459, :1518-1529
     *   exclude_cards                       util.rs:1489, :1714
     *   exclude_names                       util.rs:1498, :1717
     */
    int   original_heart_total;
    char  original_heart_operator[8];
    char  exclude_group_names[RB_CF_STR_S];
    int   cost_limit_min;
    int   cost_limit_max;
    int   has_cost_limit_min;
    int   has_cost_limit_max;
    char  groups[8][RB_CF_STR_S];
    int   n_groups;
    int   exclude_cards[RB_MAX_ZONE];
    int   n_exclude_cards;
    char  exclude_names[8][RB_CF_STR_M];
    int   n_exclude_names;
    /* R1c typed slices populated from AbilityEffect typed lists (card.c);
       when a list's n > 0 the matcher uses it instead of the CSV/JSON legacy
       field (no space splitting, no JSON re-parsing). */
    RbStrIdxList characters_idx;
    RbStrIdxList exclude_characters_idx;
    RbStrIdxList exclude_group_names_idx;
    RbStrIdxList name_fragments_idx;
    RbStrIdxList ability_filter_triggers_idx;
    RbAbBranch   or_branches_typed[4];
    uint8_t      n_or_branches_typed;
} RbCardFilter;

/* ── TIGHT-only auto-freed heap temporaries (68000 stack-frame diet) ─────────
   Uses GCC's cleanup attribute so storage is freed on EVERY exit from the
   enclosing scope (return / break / continue / goto) without per-return free
   calls. Pair with a block-local `#define var (*var_heap)` ... `#undef var` so
   the body keeps its original syntax and non-TIGHT builds keep plain stack
   objects (and identical layout/sizes). */
#ifdef RB_PROFILE_TIGHT
#include <stdlib.h>
#include <string.h>
static inline void rb_tight_cleanup_free_ptr(void *var_addr) {
    void **pp = (void **)var_addr;
    if (*pp) free(*pp);
    *pp = NULL;
}
static inline void *rb_tight_alloc_zeroed(size_t n) {
    return calloc(1, n);
}
static inline void *rb_tight_copy_buf(size_t n, const void *src) {
    void *p = malloc(n);
    if (p && src) memcpy(p, src, n);
    return p;
}
#define RB_TIGHT_HEAP_VAR(TYPE, name) \
    TYPE *name __attribute__((cleanup(rb_tight_cleanup_free_ptr))) = \
        (TYPE *)rb_tight_alloc_zeroed(sizeof(TYPE))
#define RB_TIGHT_HEAP_COPY(TYPE, name, src) \
    TYPE *name __attribute__((cleanup(rb_tight_cleanup_free_ptr))) = \
        (TYPE *)rb_tight_copy_buf(sizeof(TYPE), (src))
#define RB_TIGHT_HEAP_ARRAY(TYPE, name, count_expr) \
    TYPE *name __attribute__((cleanup(rb_tight_cleanup_free_ptr))) = \
        (TYPE *)rb_tight_alloc_zeroed((size_t)(count_expr) * sizeof(TYPE))
#define RB_TIGHT_HEAP_2D(TYPE, name, rows_expr, cols) \
    TYPE (*name)[cols] __attribute__((cleanup(rb_tight_cleanup_free_ptr))) = \
        (TYPE (*)[cols])rb_tight_alloc_zeroed((size_t)(rows_expr) * (size_t)(cols) * sizeof(TYPE))
#endif

int rb_effect_filter_subset(const AbilityEffect *e, RbCardFilter *out);
int rb_effect_filter_from_effect(const AbilityEffect *e, RbCardFilter *out);
/* rb_condition_filter_subset's declaration is GONE (checklist G3): the
   definition and this line were removed together. It had zero callers and Rust
   has no Condition-side CardFilter builder. */
/* CardFilter subset built from a card-selecting source. This used to be a bare
   `#define rb_card_filter_subset(e, out) rb_effect_filter_subset((e), (out))`,
   which was NOT a dangling declaration — the macro expanded to the fully
   implemented rb_effect_filter_subset (src/core/card.c) and tests/
   test_ported_generated.c calls it that way. But because it had no function
   body of its own, tools/dep_audit.py reported it under "declared in rabuka.h
   but never defined (MISSING)". Spelling it as a real static inline gives it a
   definition, keeps the two-argument call sites source-compatible, and clears
    the audit. A Condition argument has no home here; see the note above. */
static inline int rb_card_filter_subset(const AbilityEffect *e, RbCardFilter *out) {
    return rb_effect_filter_subset(e, out);
}
const char *rb_effect_target_name(const AbilityEffect *e);
const char *rb_effect_source_or(const AbilityEffect *e, const char *default_source);
int rb_effect_count_or(const AbilityEffect *e, int default_count);
int rb_effect_value_or_count(const AbilityEffect *e, int default_value);

/* Heart-all wildcard key ("heart00"). */
#define RB_HEART_ALL_KEY "heart00"

/* Matching helpers using the RbCardFilter struct. */
int rb_matching_ids(const RbCardFilter *f, const int *cards, int n, int *out, int max);
int rb_card_matches_filter(int card_id, const RbCardFilter *rf);
int rb_card_matches_current_blade(const GameState *g, int card_id, const RbCardFilter *rf);
int rb_matching_ids_with_current_blade(const GameState *g, const RbCardFilter *rf,
                                       const int *cards, int n, int *out, int max);
int rb_count_matching_filter(const RbCardFilter *f, const int *cards, int n);
int rb_matching_indices_filter(const RbCardFilter *f, const int *cards, int n, int *out_idx, int max);

/* constant_per_unit_units — compute the units part of a constant per_unit gain. */
int rb_constant_per_unit_units(const AbilityEffect *effect, const GameState *g, int pl,
                               int host_card_id);
/* resolve_per_unit_count — count matching cards in the per-unit zone for scaling. */
int rb_resolve_per_unit_count(const GameState *g, int pl, const char *per_unit_type,
                              const char *card_type, const char *group,
                              const char *state_filter, int host_card_id);

/* ── Duration / distinct-name helpers (engine/src/ability/util.rs) ── */
/* Mirror util.rs::DistinctType (CardName/True/Distinct are all "dedupe" variants). */
typedef enum {
    RB_DISTINCT_NONE = 0,
    RB_DISTINCT_CARDNAME,
    RB_DISTINCT_TRUE,
    RB_DISTINCT_DISTINCT
} RbDistinctType;

/* Mirror util.rs::parse_duration — maps a duration string to an RB_TEMP_* kind. */
int  rb_parse_duration(const char *s);
/* ⛔ DECLARATION DELETED 2026-10-04. `extern const char *RB_KNOWN_GROUPS[5]`
 * (the canonical group taxonomy, per Rust `util.rs:956`) was declared here and
 * **DEFINED NOWHERE in `src/`** — a dangling extern, i.e. a link error waiting
 * for the first caller. Nothing referenced it, which is exactly why it survived.
 *
 * The taxonomy itself is NOT missing from the engine:
 * `rb_card_series_matches_group` / `card_matches_group_str` recognise the five
 * groups inline. Only the exported table was absent. If a caller needs it, give
 * it a real definition alongside those functions rather than reviving this. */
/* Mirror util.rs::distinct_should_dedupe. */
int  rb_distinct_should_dedupe(RbDistinctType d);
/* Mirror util.rs::count_distinct_member_name_units — Q278/Q279 joint-aware
    distinct-name count (single-name cards dedup; a joint card adds one unit
    only when it introduces a name not already present as a single name). */
int  rb_count_distinct_member_name_units(const int *cards, int n);
/* Mirror util.rs::apply_distinct_filter — dedupes `cards` by normalized name
    when `d` is a dedupe variant, otherwise copies through. Returns out count. */
int  rb_apply_distinct_filter(const int *cards, int n, RbDistinctType d,
                              int *out, int max);
/* Mirror util.rs::apply_distinct_filter's CardName arm: dedupe by normalized
   card name, keeping the first occurrence of each name. */
int  rb_dedupe_by_normalized_name(const int *cards, int n, int *out, int max);
/* Mirror util.rs::CardFilter::check_card_property — single-property predicate
    (has_blade_heart / has_score_icon / has_all_blade), negation-aware. */
int  rb_check_card_property(const char *prop, int negation, const Card *c);
/* Mirror util.rs::filter_current_blade — post-filter candidate ids by their
    CURRENT blade total (base, or set + additive modifiers from GameState.mods). */
int  rb_filter_current_blade(const int *cands, int n, const GameState *g,
                             int blade_limit, const char *op, int *out, int max);

/* ── phases.rs: _3ds_tdbg / log_turn_start ──
    Mirrors TurnEngine debug-trace and turn-start logging helpers. No-op in
    the C port (logging infrastructure not available). */
void rb_3ds_tdbg(const char *msg);
void rb_log_turn_start(GameState *g);

/* ── Stage under-card / placement helpers (engine/src/core/zones.rs:Stage) ── */
void rb_stage_place_under_card(RbPlayer *player, int area, int card_id);
int  rb_stage_get_under_cards(const RbPlayer *player, int area, int *out, int max);
int  rb_stage_under_cards_with_hosts(const RbPlayer *player, int *out_under, int *out_host, int max);
int  rb_stage_recycle_under_cards(GameState *g, int pl, int area,
                                  int *out_wait, int *n_wait,
                                  int *out_energy, int *n_energy, int max);
int  rb_stage_can_place_card(const GameState *g, int pl, int card_id);
/* Rule 11.12: formation change moves every stage member to an area of choice
   (11.12.1), at most one member per area (11.12.2). */
int  rb_stage_formation_change(GameState *g, int pl,
                                const int *from_areas, const int *to_areas, int n);
/* Rule 6.2.1.4: the pre-game step that decides the first attacker. */
int  rb_resolve_rps_if_both_chosen(GameState *g);

/* ── Zone bag helpers (engine/src/core/zones.rs: Energy/Live/Hand/Waitroom/...) ── */
int  rb_has_cannot_baton_touch_protection(int incoming_card_id, int existing_card_id);
int  rb_energy_can_place_card(const RbPlayer *player, int card_id);
int  rb_energy_add_card(RbPlayer *player, int card_id);
/* Rule 5.9.1: paying energy turns that many active energy cards in the energy
   zone to wait. */
int  rb_energy_pay(RbPlayer *player, int amount);
/* Rust EnergyZone::remove_at / pop_back (core/zones.rs:1110-1122, :992-999):
   removing an energy card decrements active_energy_count iff the removed index
   sits inside the active prefix [0, energy_active), checked BEFORE removal. */
int  rb_energy_remove_at(RbPlayer *player, int idx);
int  rb_energy_remove_card(RbPlayer *player, int card_id);
int  rb_energy_pop_back(RbPlayer *player);
/* Rule 7.4.1: the active phase activates all wait cards in the energy zone and
   member areas. */
void rb_energy_activate_all(RbPlayer *player);
int  rb_energy_active_count(const RbPlayer *player);
int  rb_energy_deck_draw(GameState *g, int pl);
int  rb_energy_deck_is_empty(const GameState *g, int pl);
void rb_energy_set_active_count(RbPlayer *player, int count); /* EnergyZone::set_active_count */
void rb_energy_add_active(RbPlayer *player, int delta);       /* EnergyZone::add_active (saturating) */
void rb_energy_sub_active(RbPlayer *player, int delta);       /* EnergyZone::sub_active (saturating) */
int  rb_live_can_place_card(const RbPlayer *player, int card_id);
int  rb_live_add_card(RbPlayer *player, int card_id);
int  rb_live_clear(RbPlayer *player, int *out, int max);
int  rb_live_len(const RbPlayer *player);
void rb_hand_add(RbPlayer *player, int card_id);
int  rb_hand_remove_card(RbPlayer *player, int index);
int  rb_hand_len(const RbPlayer *player);
int  rb_hand_is_empty(const RbPlayer *player);
void rb_waitroom_add(RbPlayer *player, int card_id);
int  rb_waitroom_take_all(RbPlayer *player, int *out, int max);
void rb_waitroom_shuffle(GameState *g, int pl);
int  rb_waitroom_len(const RbPlayer *player);
void rb_waitroom_remove_card(RbPlayer *player, int card_id);
void rb_success_add(RbPlayer *player, int card_id);
int  rb_success_len(const RbPlayer *player);
void rb_resolution_add(GameState *g, int card_id);
/* Owner-recording form. `rb_resolution_add` keeps calling this with owner = the
 * active seat so existing behaviour is unchanged until an owner is threaded. */
void rb_resolution_add_for_owner(GameState *g, int card_id, int owner);
int  rb_resolution_clear(GameState *g, int *out, int max);
int  rb_resolution_len(const GameState *g);
void rb_record_card_movement(GameState *g, int card_id, int from_zone, int to_zone, int causer, int target);
/* Rust GameState::last_energy_placed_by_effect() (core/game_state/mod.rs:1369):
   derived from the movement batch, never latched. Defined in modifiers.c;
   called from game_state_core.c and game_state_abilities.c. */
int  rb_batch_has_effect_energy_placement(const GameState *g);

/* ── card appearance source (engine/src/core/game_state/modifiers.rs:1377-1404) ──
   `source` is an RbZone value (RB_ZONE_DISCARD for a 控え室/WAITROOM debut,
   RB_ZONE_HAND for a hand debut); a negative value means "no source" and
   records nothing, mirroring Rust's `if !source.is_empty()` guard. */
void rb_record_card_appearance(GameState *g, int card_id, int source);
int  rb_has_card_appeared_this_turn(GameState *g, int card_id);
void rb_clear_card_appearance_tracking(GameState *g);
/* First recorded source zone for `card_id` (Rust get_card_appearance_source,
   which finds the FIRST match and does not dedupe on push). Returns 0 and
   leaves *out untouched when the card has no recorded source. */
int  rb_get_card_appearance_source(const GameState *g, int card_id, RbZone *out);
/* Does the source recorded for `card_id` satisfy the ability `source` wire
   string (e.g. "discard" / "waitroom" / "hand")? 0 when nothing was recorded,
   which is how a never-recorded debut fails an 控え室から登場 gate. */
int  rb_appearance_source_matches(const GameState *g, int card_id, const char *expected_source);

/* ── Effect execution (public for testing / harness) ── */
void rb_execute_effect(GameState *g, int actor, AbilityEffect *e);
/* Like rb_execute_effect but carries the resolving card id (Rust activating_card)
   so per-card modifiers (blade/heart) attribute correctly. */
void rb_execute_effect_ex(GameState *g, int actor, AbilityEffect *e, int host_cid);


/* ── Choice API (portable shim calls these instead of reading GameState directly) ── */
int       rb_has_pending_choice(const GameState *g);
const RbChoice *rb_get_pending_choice(const GameState *g);
int       rb_resume_with_choice(GameState *g, int selected_idx); /* 0..count-1, -1=skip */
int       rb_resume_with_choice_indices(GameState *g, const int *indices, int n_indices);
void      rb_build_choice_result(const RbChoice *ch, int has_card_id, int card_id,
                                 const int *indices, int n_indices, RbChoiceResult *out);
int       rb_provide_choice_result(GameState *g, const RbChoiceResult *cr);
void      rb_clear_pending_choice(GameState *g);
void      rb_queue_set_pending_choice(GameState *g, const RbChoice *choice);
void      rb_queue_pause_for_choice(GameState *g, const RbChoice *choice);

#endif /* RABUKA_H */
