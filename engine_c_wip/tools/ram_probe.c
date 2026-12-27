/* RAM audit probe: prints sizeof/offsetof of the big structures and the big
 * GameState members. Not a test; compiled standalone against the live header. */
#include <stdio.h>
#include <stddef.h>
#include "rabuka_internal.h"
#include "test_game.h"

#define SZ(t)      printf("sizeof %-32s %8zu\n", #t, sizeof(t))
#define OFF(t, f)  printf("offsetof %-20s %-22s %8zu (size %zu)\n", #t, #f, offsetof(t, f), sizeof(((t *)0)->f))

int main(void)
{
    SZ(GameState);
    SZ(TestGame);
    SZ(RbPlayer);
    SZ(RbBag);
    SZ(RbMods);
    SZ(RbAbilityQueue);
    SZ(RbQueueEntry);
    SZ(RbChoice);
    SZ(Ability);
    SZ(AbilityEffect);
    SZ(RbLiveSnapshot);
    SZ(RbTempEffect);
    SZ(RbDelayedGainedEffect);
    SZ(RbReplacementEffect);
    SZ(RbAbilityInvalidation);
    SZ(RbYellMod);
    SZ(RbBatchMovement);
    SZ(RbPositionChangeEvent);
    SZ(AutoAbilityOption);

    printf("-- GameState members --\n");
    OFF(GameState, p);
    OFF(GameState, mods);
    OFF(GameState, queue);
    OFF(GameState, activation_keepalive);
    OFF(GameState, snapshots);
    OFF(GameState, temp_effects);
    OFF(GameState, delayed_gained_effects);
    OFF(GameState, prohibition);
    OFF(GameState, prohibition_effects);
    OFF(GameState, replacement_effects);
    OFF(GameState, gained_card_abilities);
    OFF(GameState, gained_card_ids);
    OFF(GameState, gained_card_n);
    OFF(GameState, ability_invalidations);
    OFF(GameState, entry_keepalive);
    OFF(GameState, cont_keepalive);
    OFF(GameState, rule_log);
    OFF(GameState, live_pre_score);
    OFF(GameState, cards_activated_this_turn);
    OFF(GameState, moved_this_turn);
    OFF(GameState, turn_state_changes);
    OFF(GameState, resolution_moved);
    OFF(GameState, card_appearance_source_card);
    OFF(GameState, card_appearance_source_zone);
    OFF(GameState, game_state_history);
    OFF(GameState, keep_shuffle_under_snapshot);
    OFF(GameState, stage_hearts);
    OFF(GameState, revealed_cards);
    OFF(GameState, performance_resume_yell_cards);
    OFF(GameState, recently_moved);
    OFF(GameState, those_cards);
    OFF(GameState, recently_appeared);
    OFF(GameState, recently_state_changed);
    OFF(GameState, selected_cards);
    OFF(GameState, resolution_owners);
    OFF(GameState, state_change_from);
    OFF(GameState, state_change_to);
    OFF(GameState, cannot_active_cards);
    OFF(GameState, revealed_cost_cards);
    OFF(GameState, cards_paid_cost_this_turn);
    OFF(GameState, turn_area_movements);
    return 0;
}
