#include "rabuka_internal.h"
#include "rb_wire_schema_gen.h"
#include <string.h>

/* ====================================================================
 *  Port of engine/src/ability/enums.rs
 *  Strongly-typed ability enums: Zone, TargetPlayer, PlacementTarget,
 *  ActionType, ConditionType, SelectTargetKind, EffectCardType,
 *  EffectState, plus their wire-string helpers.
 *
 *  ACTION-TYPE TABLE INVARIANT (the drift that was here until 2026-10-02).
 *  RbActionType in rabuka.h ends at RB_ACTION_COUNT_AS_MULTIPLE, so the three
 *  ActionType tables below must each have exactly one row per declared
 *  ordinal, and `to_str`/`label`/`from_str` must agree on every string:
 *
 *      n_rows(to_str) == n_rows(label) == RB_ACTION_COUNT_AS_MULTIPLE + 1
 *
 *  It held for 66 of 68 ordinals. RB_ACTION_REPLACEMENT_APPEAR_WAIT and
 *  RB_ACTION_COUNT_AS_MULTIPLE were APPENDED to the enum in rabuka.h (see the
 *  note at rabuka.h:625) after this file was written, and nobody re-opened
 *  these tables, so `rb_action_type_from_str` answered -1 for the two wire
 *  strings describe.rs:191 and :206 dispatch on. Nothing warned: a decode
 *  table with a default arm is BUILT to swallow exactly that omission.
 *
 *  When a variant is appended to RbActionType, these three tables have to be
 *  extended in the same edit. The mechanical sweep (walk ordinals 0..last,
 *  require all three tables to answer, require from_str(to_str(x)) == x) is
 *  what a test should own; tests/test_audit_actions.c
 *  (`action_type_from_str_knows_both`) pins these two literals specifically
 *  and was RED until now.
 * ==================================================================== */

/* ── TargetPlayer helpers (from_str generated in rb_wire_schema_gen.h) ── */
const char *rb_target_player_to_str(int tp) {
    switch (tp) {
        case RB_TARGET_SELF:      return "self";
        case RB_TARGET_OPPONENT:  return "opponent";
        case RB_TARGET_BOTH:      return "both";
        case RB_TARGET_EITHER:    return "either";
        default:                  return NULL;
    }
}

/* ── Operator helpers (core/card/condition.rs:267-302; from_str generated) ── */
const char *rb_operator_to_str(int op) {
    switch (op) {
        case RB_OP_GE:  return ">=";
        case RB_OP_LTE: return "<=";
        case RB_OP_GT:  return ">";
        case RB_OP_LT:  return "<";
        case RB_OP_EQ:  return "=";
        default:        return NULL;
    }
}

/* ── ZoneId helpers (core/types.rs:810-953; from_str generated) ── */
int rb_core_zone_from_source_str(const char *s) {
    int z = rb_core_zone_from_str(s);
    return z >= 0 ? z : RB_CORE_ZONE_UNKNOWN;
}

const char *rb_core_zone_to_str(int z) {
    switch (z) {
        case RB_CORE_ZONE_STAGE: return "stage";
        case RB_CORE_ZONE_STAGE_CENTER: return "center";
        case RB_CORE_ZONE_STAGE_LEFT: return "left";
        case RB_CORE_ZONE_STAGE_RIGHT: return "right";
        case RB_CORE_ZONE_HAND: return "hand";
        case RB_CORE_ZONE_DECK: return "deck";
        case RB_CORE_ZONE_DECK_TOP: return "deck_top";
        case RB_CORE_ZONE_DECK_BOTTOM: return "deck_bottom";
        case RB_CORE_ZONE_DECK_TOP_OR_BOTTOM: return "deck_top_or_bottom";
        case RB_CORE_ZONE_DISCARD: return "discard";
        case RB_CORE_ZONE_WAITROOM: return "waitroom";
        case RB_CORE_ZONE_ENERGY: return "energy";
        case RB_CORE_ZONE_ENERGY_ZONE: return "energy_zone";
        case RB_CORE_ZONE_ENERGY_DECK: return "energy_deck";
        case RB_CORE_ZONE_SUCCESS_ZONE: return "success_zone";
        case RB_CORE_ZONE_LIVE_CARD_ZONE: return "live_card_zone";
        case RB_CORE_ZONE_SUCCESS_LIVE_ZONE: return "success_live_zone";
        case RB_CORE_ZONE_EMPTY_AREA: return "empty_area";
        case RB_CORE_ZONE_SAME_AREA: return "same_area";
        case RB_CORE_ZONE_UNDER_MEMBER: return "under_member";
        case RB_CORE_ZONE_LOOKED_AT: return "looked_at";
        case RB_CORE_ZONE_LOOKED_AT_REMAINING: return "looked_at_remaining";
        case RB_CORE_ZONE_REVEALED_CARDS: return "revealed_cards";
        case RB_CORE_ZONE_SELECTED_CARDS: return "selected_cards";
        case RB_CORE_ZONE_THOSE_CARDS: return "those_cards";
        case RB_CORE_ZONE_PRECEDING_MOVED: return "preceding_moved";
        case RB_CORE_ZONE_RECENTLY_MOVED: return "recently_moved";
        case RB_CORE_ZONE_FRONT: return "front";
        case RB_CORE_ZONE_LIVE_TOTAL: return "live_total";
        case RB_CORE_ZONE_RESOLUTION: return "resolution";
        case RB_CORE_ZONE_EXCLUSION_ZONE: return "exclusion_zone";
        case RB_CORE_ZONE_UNKNOWN: return "unknown";
        default: return NULL;
    }
}

int rb_core_zone_equivalent(int a, int b) {
    return a == b ||
        (a == RB_CORE_ZONE_DISCARD && b == RB_CORE_ZONE_WAITROOM) ||
        (a == RB_CORE_ZONE_WAITROOM && b == RB_CORE_ZONE_DISCARD) ||
        (a == RB_CORE_ZONE_ENERGY && b == RB_CORE_ZONE_ENERGY_ZONE) ||
        (a == RB_CORE_ZONE_ENERGY_ZONE && b == RB_CORE_ZONE_ENERGY);
}

/* ── ActionType helpers ── */
/* ActionType is the engine's action vocabulary, not the rulebook's, so only
 * the variants that name a rulebook procedure carry a rule number:
 *   draw_card / draw_until_count = 引く (5.6)
 *   change_state = アクティブ/ウェイトにする (5.2)
 *   look_at = 上から見る (5.7)
 *   shuffle = シャッフルする (5.5)
 *   pay_energy = を支払う (5.9)
 *   place_energy_under_member = （メンバーの）下に置く (5.10)
 *   position_change = ポジションチェンジ (11.11)
 *   play_baton_touch = バトンタッチ (9.6.2.3.3)
 *   perform_yell = エール (8.3.12)
 *   reduce_live_card_set_limit = ライブカードセットの上限 (8.2.2)
 * The modify/set/grant actions change card information (2.6-2.11) through
 * the continuous-effect layers of 9.9.1. Everything else (compound and
 * conditional execution, restrictions, choice plumbing) is engine structure
 * with no rulebook counterpart.
 * rb_action_type_from_str is generated from Rust's wire_tables! in
 * rb_wire_schema_gen.h; drift is now a generator failure, not a silent -1. */

const char *rb_action_type_to_str(int at) {
    switch (at) {
        case RB_ACTION_DRAW_CARD:                  return "draw_card";
        case RB_ACTION_DRAW_UNTIL_COUNT:            return "draw_until_count";
        case RB_ACTION_MOVE_CARDS:                  return "move_cards";
        case RB_ACTION_DISCARD_CARD:                return "discard_card";
        case RB_ACTION_SELECT:                      return "select";
        case RB_ACTION_SELECT_NUMBER:               return "select_number";
        case RB_ACTION_SELECT_CARDS:                return "select_cards";
        case RB_ACTION_LOOK_AND_SELECT:             return "look_and_select";
        case RB_ACTION_LOOK_AT:                     return "look_at";
        case RB_ACTION_REVEAL:                      return "reveal";
        case RB_ACTION_REVEAL_PER_GROUP:            return "reveal_per_group";
        case RB_ACTION_REVEAL_UNTIL_LIVE_CARD:      return "reveal_until_live_card";
        case RB_ACTION_REVEAL_UNTIL_CHOSEN_CARD:    return "reveal_until_chosen_card";
        case RB_ACTION_CHANGE_STATE:                return "change_state";
        case RB_ACTION_POSITION_CHANGE:             return "position_change";
        case RB_ACTION_ROTATION:                    return "rotation";
        case RB_ACTION_PLACE_ENERGY_UNDER_MEMBER:   return "place_energy_under_member";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS_SUCCESS: return "modify_required_hearts_success";
        case RB_ACTION_GAIN_RESOURCE:               return "gain_resource";
        case RB_ACTION_PAY_ENERGY:                  return "pay_energy";
        case RB_ACTION_GAIN_ABILITY:                return "gain_ability";
        case RB_ACTION_GAIN_ABILITY_FROM_SOURCE:    return "gain_ability_from_source";
        case RB_ACTION_INVALIDATE_ABILITY:          return "invalidate_ability";
        case RB_ACTION_REPLACEMENT_APPEAR_WAIT:      return "replacement_appear_wait";
        case RB_ACTION_COUNT_AS_MULTIPLE:            return "count_as_multiple";
        case RB_ACTION_GRANT_BLADE_HEART:            return "grant_blade_heart";
        case RB_ACTION_TRANSFORM_HEART_COLORS:       return "transform_heart_colors";
        case RB_ACTION_SUPPRESS_ABILITY_TRIGGER:    return "suppress_ability_trigger";
        case RB_ACTION_ACTIVATE_ABILITY:            return "activate_ability";
        case RB_ACTION_MODIFY_COST:                 return "modify_cost";
        case RB_ACTION_MODIFY_YELL_SOURCE:          return "modify_yell_source";
        case RB_ACTION_SET_COST:                    return "set_cost";
        case RB_ACTION_SET_CARD_IDENTITY:           return "set_card_identity";
        case RB_ACTION_SET_COST_TO_USE:             return "set_cost_to_use";
        case RB_ACTION_MODIFY_SCORE:                return "modify_score";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS:      return "modify_required_hearts";
        case RB_ACTION_SET_BLADE_TYPE:              return "set_blade_type";
        case RB_ACTION_SET_BLADE_COUNT:             return "set_blade_count";
        case RB_ACTION_SET_HEART_TYPE:              return "set_heart_type";
        case RB_ACTION_SPECIFY_HEART_COLOR:         return "specify_heart_color";
        case RB_ACTION_CHOOSE_REQUIRED_HEARTS:      return "choose_required_hearts";
        case RB_ACTION_SEQUENTIAL:                  return "sequential";
        case RB_ACTION_CONDITIONAL_ALTERNATIVE:     return "conditional_alternative";
        case RB_ACTION_CONDITIONAL_ON_RESULT:       return "conditional_on_result";
        case RB_ACTION_CONDITIONAL_ON_OPTIONAL:     return "conditional_on_optional";
        case RB_ACTION_RESTRICTION:                 return "restriction";
        case RB_ACTION_ACTIVATION_RESTRICTION:      return "activation_restriction";
        case RB_ACTION_MODIFY_LIMIT:                return "modify_limit";
        case RB_ACTION_SHUFFLE:                     return "shuffle";
        case RB_ACTION_RE_YELL:                     return "re_yell";
        case RB_ACTION_CUSTOM:                      return "custom";
        case RB_ACTION_DO_NOTHING:                  return "do_nothing";
        case RB_ACTION_CHOICE:                      return "choice";
        case RB_ACTION_REPEAT_PROCEDURE:            return "repeat_procedure";
        case RB_ACTION_DISCARD_UNTIL_COUNT:         return "discard_until_count";
        case RB_ACTION_ALL_BLADE_TIMING:            return "all_blade_timing";
        case RB_ACTION_REDUCE_LIVE_CARD_SET_LIMIT:  return "reduce_live_card_set_limit";
        case RB_ACTION_CHOOSE_TARGET_PLAYER:        return "choose_target_player";
        case RB_ACTION_PLAY_BATON_TOUCH:            return "play_baton_touch";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS_GLOBAL: return "modify_required_hearts_global";
        case RB_ACTION_MODIFY_YELL_COUNT:           return "modify_yell_count";
        case RB_ACTION_ACTIVATION_COST:             return "activation_cost";
        case RB_ACTION_PERFORM_YELL:                return "perform_yell";
        case RB_ACTION_CONDITIONAL_OPTIONAL:        return "conditional_optional";
        case RB_ACTION_COMPOUND_ACTION:             return "compound_action";
        case RB_ACTION_OPPONENT_ACTION:             return "opponent_action";
        case RB_ACTION_ACTION_BY:                   return "action_by";
        case RB_ACTION_SEQUENTIAL_COST:             return "sequential_cost";
        case RB_ACTION_CHOICE_CONDITION:            return "choice_condition";
        case RB_ACTION_ENERGY_CONDITION:            return "energy_condition";
        case RB_ACTION_ENERGY_PLACEMENT:            return "energy_placement";
        case RB_ACTION_ENERGY_STATE_CHANGE:         return "energy_state_change";
        default:                                    return NULL;
    }
}

const char *rb_action_type_label(int at) {
    switch (at) {
        case RB_ACTION_DRAW_CARD:                       return "Draw Card";
        case RB_ACTION_DRAW_UNTIL_COUNT:                return "Draw Until Count";
        case RB_ACTION_CHOOSE_TARGET_PLAYER:            return "Choose Target Player";
        case RB_ACTION_MOVE_CARDS:                      return "Move Cards";
        case RB_ACTION_DISCARD_CARD:                    return "Discard Card";
        case RB_ACTION_SELECT:                          return "Select";
        case RB_ACTION_SELECT_NUMBER:                   return "Select Number";
        case RB_ACTION_SELECT_CARDS:                    return "Select Cards";
        case RB_ACTION_LOOK_AND_SELECT:                 return "Look and Select";
        case RB_ACTION_LOOK_AT:                         return "Look At";
        case RB_ACTION_REVEAL:                          return "Reveal";
        case RB_ACTION_REVEAL_PER_GROUP:                return "Reveal Per Group";
        case RB_ACTION_REVEAL_UNTIL_LIVE_CARD:          return "Reveal Until Live Card";
        case RB_ACTION_REVEAL_UNTIL_CHOSEN_CARD:        return "Reveal Until Chosen Card";
        case RB_ACTION_CHANGE_STATE:                    return "Change State";
        case RB_ACTION_POSITION_CHANGE:                 return "Position Change";
        case RB_ACTION_ROTATION:                        return "Rotation";
        case RB_ACTION_PLACE_ENERGY_UNDER_MEMBER:       return "Place Energy Under Member";
        case RB_ACTION_SET_CARD_IDENTITY:               return "Set Card Identity";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS_SUCCESS:  return "Modify Required Hearts (Success)";
        case RB_ACTION_GAIN_RESOURCE:                   return "Gain Resource";
        case RB_ACTION_PAY_ENERGY:                      return "Pay Energy";
        case RB_ACTION_GAIN_ABILITY:                    return "Gain Ability";
        case RB_ACTION_GAIN_ABILITY_FROM_SOURCE:        return "Gain Ability from Source";
        case RB_ACTION_INVALIDATE_ABILITY:              return "Invalidate Ability";
        case RB_ACTION_REPLACEMENT_APPEAR_WAIT:        return "Replacement: Appear Wait";
        case RB_ACTION_COUNT_AS_MULTIPLE:              return "Count As Multiple";
        case RB_ACTION_GRANT_BLADE_HEART:              return "Grant Blade Heart";
        case RB_ACTION_TRANSFORM_HEART_COLORS:         return "Transform Heart Colors";
        case RB_ACTION_SUPPRESS_ABILITY_TRIGGER:        return "Suppress Ability Trigger";
        case RB_ACTION_ACTIVATE_ABILITY:                return "Activate Ability";
        case RB_ACTION_MODIFY_SCORE:                    return "Modify Score";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS:          return "Modify Required Hearts";
        case RB_ACTION_MODIFY_YELL_SOURCE:              return "Modify Yell Source";
        case RB_ACTION_MODIFY_COST:                     return "Modify Cost";
        case RB_ACTION_SET_COST:                        return "Set Cost";
        case RB_ACTION_SET_COST_TO_USE:                 return "Set Cost to Use";
        case RB_ACTION_SET_BLADE_TYPE:                  return "Set Blade Type";
        case RB_ACTION_SET_BLADE_COUNT:                 return "Set Blade Count";
        case RB_ACTION_SET_HEART_TYPE:                  return "Set Heart Type";
        case RB_ACTION_SPECIFY_HEART_COLOR:             return "Specify Heart Color";
        case RB_ACTION_CHOOSE_REQUIRED_HEARTS:          return "Choose Required Hearts";
        case RB_ACTION_SEQUENTIAL:                      return "Sequential";
        case RB_ACTION_CONDITIONAL_ALTERNATIVE:         return "Conditional Alternative";
        case RB_ACTION_CONDITIONAL_ON_RESULT:           return "Conditional on Result";
        case RB_ACTION_CONDITIONAL_ON_OPTIONAL:         return "Conditional on Optional";
        case RB_ACTION_RESTRICTION:                     return "Restriction";
        case RB_ACTION_ACTIVATION_RESTRICTION:          return "Activation Restriction";
        case RB_ACTION_MODIFY_LIMIT:                    return "Modify Limit";
        case RB_ACTION_SHUFFLE:                         return "Shuffle";
        case RB_ACTION_RE_YELL:                         return "Re Yell";
        case RB_ACTION_CUSTOM:                          return "Custom";
        case RB_ACTION_DO_NOTHING:                      return "Do Nothing";
        case RB_ACTION_CHOICE:                          return "Choice";
        case RB_ACTION_REPEAT_PROCEDURE:                return "Repeat Procedure";
        case RB_ACTION_DISCARD_UNTIL_COUNT:             return "Discard Until Count";
        case RB_ACTION_ALL_BLADE_TIMING:                return "All Blade Timing";
        case RB_ACTION_REDUCE_LIVE_CARD_SET_LIMIT:      return "Reduce Live Card Set Limit";
        case RB_ACTION_PLAY_BATON_TOUCH:                return "Play Baton Touch";
        case RB_ACTION_MODIFY_REQUIRED_HEARTS_GLOBAL:   return "Modify Required Hearts (Global)";
        case RB_ACTION_MODIFY_YELL_COUNT:               return "Modify Yell Count";
        case RB_ACTION_ACTIVATION_COST:                 return "Activation Cost";
        case RB_ACTION_PERFORM_YELL:                    return "Perform Yell";
        case RB_ACTION_CONDITIONAL_OPTIONAL:            return "Conditional Optional";
        case RB_ACTION_COMPOUND_ACTION:                 return "Compound Action";
        case RB_ACTION_OPPONENT_ACTION:                 return "Opponent Action";
        case RB_ACTION_ACTION_BY:                       return "Action By";
        case RB_ACTION_SEQUENTIAL_COST:                 return "Sequential Cost";
        case RB_ACTION_CHOICE_CONDITION:                return "Choice Condition";
        case RB_ACTION_ENERGY_CONDITION:                return "Energy Condition";
        case RB_ACTION_ENERGY_PLACEMENT:                return "Energy Placement";
        case RB_ACTION_ENERGY_STATE_CHANGE:             return "Energy State Change";
        default:                                        return NULL;
    }
}

/* ── SelectTargetKind helpers ── */
/* SelectTargetKind names what a SelectTarget choice asks for. The rulebook
 * procedures among them:
 *   double_baton_touch = バトンタッチ (9.6.2.3.3)
 *   apply_replacement = 置換効果 (9.10)
 *   choose_required_hearts = 必要ハート (2.11)
 *   heart_color = ハートの色の選択 (2.1.1.4)
 *   draw_any_number = '（数値）枚まで引く' (5.6.3)
 *   pay_cost_all:discard_all = コストの支払い (9.4)
 * The remaining values route engine state and have no rulebook counterpart.
 */
/* rb_select_target_kind_from_str is generated in rb_wire_schema_gen.h. */

/* ── EffectCardType helpers ── */
/* The three known values are the card types of 2.2.2 -- member_card /
 * live_card / energy_card (メンバー / ライブ / エネルギー). RB_ECT_OTHER is
 * the catch-all for any other spelling, which names no card type.
 */
/* rb_effect_card_type_from_str is generated in rb_wire_schema_gen.h. */

const char *rb_effect_card_type_as_str(int ect) {
    switch (ect) {
        case RB_ECT_MEMBER_CARD: return "member_card";
        case RB_ECT_LIVE_CARD:   return "live_card";
        case RB_ECT_ENERGY_CARD: return "energy_card";
        case RB_ECT_OTHER:       return "";
        default:                 return NULL;
    }
}

/* ── EffectState helpers ── */
/* "active" and "wait" are the two 向きを表す状態 of 4.3.2: アクティブ状態
 * (4.3.2.1) and ウェイト状態 (4.3.2.2). RB_ES_OTHER is the catch-all for
 * spellings that name neither.
 */
const char *rb_effect_state_as_str(int es) {
    switch (es) {
        case RB_ES_ACTIVE: return "active";
        case RB_ES_WAIT:   return "wait";
        case RB_ES_OTHER:  return "";
        default:           return NULL;
    }
}

/* ── AbilityZone helpers (RbAbilityZone enum declared in rabuka.h) ── */
/* AbilityZone is the zone vocabulary card text uses. Entries that name a
 * rulebook zone (section 4):
 *   hand 4.11, stage 4.4, center/left/right 4.5.2.1 (メンバーエリア),
 *   discard/waitroom 4.12, energy/energy_zone 4.7, deck (with deck_top and
 *   deck_bottom) 4.8, energy_deck 4.9, success_zone/success_live_zone 4.10,
 *   live_card_zone 4.6, under_member 4.5.5, resolution 4.14,
 *   exclusion_zone 4.13.
 * The remaining entries (looked_at, looked_at_remaining, revealed_cards,
 * selected_cards, those_cards, preceding_moved, recently_moved, empty_area,
 * same_area, unknown) are engine bookkeeping, not zones the rules define.
 */

/* rb_ability_zone_from_str is generated from Rust ZoneId in
   rb_wire_schema_gen.h. Note that ZoneId::Energy ("energy") and
   ZoneId::EnergyZone ("energy_zone") are DISTINCT variants, matching Rust's
   describe rendering (core/types.rs:907); never collapse them. */

const char *rb_ability_zone_to_str(int z) {
    switch (z) {
        case RB_ABILITY_ZONE_HAND:                return "hand";
        case RB_ABILITY_ZONE_STAGE:               return "stage";
        case RB_ABILITY_ZONE_STAGE_CENTER:        return "center";
        case RB_ABILITY_ZONE_STAGE_LEFT:          return "left";
        case RB_ABILITY_ZONE_STAGE_RIGHT:         return "right";
        case RB_ABILITY_ZONE_DISCARD:             return "discard";
        case RB_ABILITY_ZONE_WAITROOM:            return "waitroom";
        case RB_ABILITY_ZONE_ENERGY:              return "energy";
        case RB_ABILITY_ZONE_ENERGY_ZONE:         return "energy_zone";
        case RB_ABILITY_ZONE_DECK:                return "deck";
        case RB_ABILITY_ZONE_DECK_TOP:            return "deck_top";
        case RB_ABILITY_ZONE_DECK_BOTTOM:         return "deck_bottom";
        case RB_ABILITY_ZONE_SUCCESS_ZONE:        return "success_zone";
        case RB_ABILITY_ZONE_LIVE_CARD_ZONE:      return "live_card_zone";
        case RB_ABILITY_ZONE_SUCCESS_LIVE_ZONE:   return "success_live_zone";
        case RB_ABILITY_ZONE_ENERGY_DECK:         return "energy_deck";
        case RB_ABILITY_ZONE_EMPTY_AREA:          return "empty_area";
        case RB_ABILITY_ZONE_SAME_AREA:           return "same_area";
        case RB_ABILITY_ZONE_UNDER_MEMBER:        return "under_member";
        case RB_ABILITY_ZONE_LOOKED_AT:           return "looked_at";
        case RB_ABILITY_ZONE_REVEALED_CARDS:      return "revealed_cards";
        case RB_ABILITY_ZONE_SELECTED_CARDS:      return "selected_cards";
        case RB_ABILITY_ZONE_RESOLUTION:          return "resolution";
        case RB_ABILITY_ZONE_EXCLUSION_ZONE:      return "exclusion_zone";
        case RB_ABILITY_ZONE_PRECEDING_MOVED:     return "preceding_moved";
        case RB_ABILITY_ZONE_RECENTLY_MOVED:      return "recently_moved";
        case RB_ABILITY_ZONE_THOSE_CARDS:         return "those_cards";
        case RB_ABILITY_ZONE_LOOKED_AT_REMAINING: return "looked_at_remaining";
        case RB_ABILITY_ZONE_DECK_TOP_OR_BOTTOM:  return "deck_top_or_bottom";
        case RB_ABILITY_ZONE_FRONT:               return "front";
        case RB_ABILITY_ZONE_UNKNOWN:             return "unknown";
        case RB_ABILITY_ZONE_LIVE_TOTAL:          return "live_total";
        default:                                   return NULL;
    }
}

const char *rb_ability_zone_as_str(int z) {
    return rb_ability_zone_to_str(z);
}

int rb_ability_zone_from_source_str(const char *s) {
    int z = rb_ability_zone_from_str(s);
    return (z < 0) ? RB_ABILITY_ZONE_UNKNOWN : z;
}

int rb_core_zone_is(const char *s, int zone) {
    return zone >= 0 && rb_core_zone_from_str(s) == zone;
}
