#include "rabuka_internal.h"
#include "rb_wire_schema_gen.h"
#include <string.h>

/* ====================================================================
 *  Port of engine/src/ability/enums.rs
 *  Strongly-typed ability enums: Zone, TargetPlayer, PlacementTarget,
 *  ActionType, ConditionType, SelectTargetKind, EffectCardType,
 *  EffectState, plus their wire-string helpers.
 *
 *  Every closed-set wire decoder AND encoder (`*_from_str`, `*_to_str`,
 *  `*_as_str`) is generated from the Rust vocabularies into
 *  rb_wire_schema_gen.h; `make regen-check` fails on drift. Only the
 *  human-facing `rb_action_type_label` switch below stays hand-written
 *  (Rust's phrasing is intentionally irregular).
 * ==================================================================== */

/* ── ZoneId helpers (core/types.rs:810-953; from_str generated) ── */
int rb_core_zone_from_source_str(const char *s) {
    int z = rb_core_zone_from_str(s);
    return z >= 0 ? z : RB_CORE_ZONE_UNKNOWN;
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
 * rb_action_type_from_str AND rb_action_type_to_str are generated from Rust's
 * single wire_tables! list in rb_wire_schema_gen.h; C-only aliases/extras live
 * in tools/gen_wire_schema.py. Only the human-facing label table below stays
 * hand-written (Rust's phrasing is intentionally irregular). */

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

/* EffectCardType (2.2.2: member_card / live_card / energy_card) and EffectState
 * (4.3.2: active / wait) wire decoders and encoders are generated in
 * rb_wire_schema_gen.h. RB_ECT_OTHER / RB_ES_OTHER encode as "" (C's compact
 * enums carry no Rust Other(ArcStr) payload). */

/* ── ZoneId helpers (RbCoreZone enum declared in rabuka.h) ── */
/* ZoneId is the single zone vocabulary used by card text and engine state.
 * Entries that name a rulebook zone (section 4):
 *   hand 4.11, stage 4.4, center/left/right 4.5.2.1 (メンバーエリア),
 *   discard/waitroom 4.12, energy/energy_zone 4.7, deck (with deck_top and
 *   deck_bottom) 4.8, energy_deck 4.9, success_zone/success_live_zone 4.10,
 *   live_card_zone 4.6, under_member 4.5.5, resolution 4.14,
 *   exclusion_zone 4.13.
 * The remaining entries (looked_at, looked_at_remaining, revealed_cards,
 * selected_cards, those_cards, preceding_moved, recently_moved, empty_area,
 * same_area, unknown) are engine bookkeeping, not zones the rules define.
 */

/* rb_core_zone_from_str and rb_core_zone_to_str are generated from Rust
   ZoneId in rb_wire_schema_gen.h. Note that ZoneId::Energy ("energy") and
   ZoneId::EnergyZone ("energy_zone") are DISTINCT variants, matching Rust's
   describe rendering (core/types.rs:907); never collapse them. */

int rb_core_zone_is(const char *s, int zone) {
    return zone >= 0 && rb_core_zone_from_str(s) == zone;
}
