#ifndef RABUKA_INTERNAL_H
#define RABUKA_INTERNAL_H

#include "rabuka.h"
#include <stdio.h>

/* ── Cached debug/log facility ── */
int  rb_debug_enabled(const char *name);
void rb_debug_reset_cache(void);
#define RB_DEBUG_LOG(...) do { if (rb_debug_enabled("RB_MOVE_DEBUG")) fprintf(stderr, __VA_ARGS__); } while (0)

/* Typed effect-extra setter by generated field id (no key lookup). */
int  rb_effect_set_extra_id(AbilityEffect *e, int id, const char *val);

/* Deferred opponent-live-start required-heart modifiers
   (engine/src/ability/effects/required_hearts.rs). */
void rb_queue_opponent_live_start_heart_mod(GameState *g, int actor,
                                             const AbilityEffect *effect);
void rb_apply_pending_live_start_heart_mods(GameState *g, int pl);

/* Owned pointer-vector helper for the resolver continuation lists
   (pending_repeat_actions / pending_deferred_costs / paused_cmd_keep and
   awaiting.choice_options live on RbResolverState.awaiting; P2 steps 5-9);
   no fixed capacity. */
int  rb_effect_vec_reserve(AbilityEffect ***arr, int *cap, int need);

/* ── Ability cost payment (engine/src/ability/cost.rs) ── */
int rb_pay_cost(GameState *g, int actor, const AbilityEffect *cost);
/* Pay `ab->cost` after the per-unit modify_cost fold (resolver.rs:1090-1112
   pay_ability_cost -> adjusted_cost_after_modify). The inline activation path
   (engine.c) used the raw cost, so 「成功ライブカード1枚につき…コストを1減らす」
   never reduced anything there. Same fold as pca_resolve_entry. */
/* QA Q228: the per-group energy reduction is part of the activation cost. */
int rb_pay_cost_adjusted(GameState *g, int actor, Ability *ab);
/* Whether the ability's effect tree carries a modify_cost node. */
int rb_effect_has_modify_cost(const AbilityEffect *effect);
/* Pay `cost` after folding the per-unit modify_cost found in `effect_tree`. */
int rb_pay_cost_with_modify(GameState *g, int actor, const AbilityEffect *cost,
                            const AbilityEffect *effect_tree);
int rb_validate_cost(const GameState *g, int actor, const AbilityEffect *cost);
int rb_pay_deferred_costs(GameState *g, int actor, const AbilityEffect *cost);
/* rb_invalidate_ability, rb_activate_ability_effect, rb_effect_modify_hearts:
   DECLARATIONS DELETED 2026-10-05 (main). Their bodies went on 2026-10-02 and
   the prototypes outlived them -- verified zero definitions across all objects
   via `nm --defined-only` plus a source scan. A prototype with no definition is
   a live link landmine: the first caller added anywhere gets a linker error
   that names unrelated code. The 2026-10-04 tombstone claimed these were
   already deleted; they were not. Do NOT re-add without reading
   CENSUS_wiring.md -- they may be dead for a reason. */
/* rb_execute_effect_via_registry and rb_translated_execute_custom_effect:
   DECLARATIONS DELETED 2026-10-05. The 2026-10-04 tombstone below CLAIMED
   these two were already deleted; they were not -- both prototypes were still
   live at this line and neither has a definition anywhere (verified: zero
   definitions across all 52 .o via `nm --defined-only`, and zero definitions
   by source scan). A prototype with no definition is a live link landmine.
   Tombstone also listed rb_invalidate_ability, rb_activate_ability_effect and
   rb_effect_modify_hearts as deleted; those three are STILL declared three
   lines up and are equally undefined -- noted here rather than deleted,
   because they are outside this change's scope. (rb_load_rom is NOT one of
   these: its declaration is correctly wrapped in the same #ifdef RB_ROM_STRINGS
   as its definition.) */
/* C6 reader for the stage-select intent. The writers are the two
   pay_cost_change_state prompt sites in cost.c (Rust handlers.rs:965-966 and
   :1571-1572 set `awaiting.stage_select_intent = Some(ChangeStateWait)`);
   Rust READS it once, choice.rs:2174, with `.take()`, in
   handle_stage_selection's is_select_action branch. Returns 1 for
   ChangeStateWait and CLEARS the latch (Rust's `.take()`), so it is consumed by
   the first stage-selection answer and cannot be applied twice. 1 is the only
   intent this port can express today; a producer for a second intent needs a
   second value here. */
int rb_cost_take_stage_select_intent(GameState *g);
/* Producer-side writer for the same slot (Rust sets
   `awaiting.stage_select_intent` at the prompt site). Values:
     1 = ChangeStateWait (cost.c's change_state producers),
     2 = PlaceEnergyDeckUnder (effects/misc.c h_place_energy_under_member,
         Rust energy.rs:462-463). */
void rb_cost_set_stage_select_intent(GameState *g, int v);
int rb_handle_optional_cost_payment(GameState *g, int actor, const AbilityEffect *cost, int pay);
/* Writer for the C's latch twin of Rust `awaiting.energy_payment`
   (effects/energy.rs:589, settled at cost/handlers.rs:2193-2215).
   Defined in cost.c, called from misc.c. */
void rb_cost_set_pending_energy_payment(GameState *g, int count);
/* R3e-2: reset GameState.cost_tx (frees owned clones, deferred_host = -1). */
void rb_cost_tx_reset(GameState *g);
int rb_handle_pay_cost_all_discard(GameState *g, int actor, const char *selected);
int rb_compute_play_cost(const GameState *g, int actor, int card_id, int set_override);
/* NOT deleted, unlike its three former neighbours above: MEASURED 3 live callers,
   tests/test_parity_conc_cost_card.c:296, :331 and :349, whose oracle is
   handlers.rs:936-949. Its host_cid / is_activation arguments are not Rust's --
   handlers.rs:858 `pay_cost_change_state(&mut self, gs, cost)` takes neither,
   so this is the one remaining C-only spelling of the group.

   DELETED 2026-10-05, each in the SAME edit as its cost.c definition:
   rb_cost_has_skip_prompt, rb_get_change_state_candidates, rb_pay_cost_move_cards.
   All three were one-line forwarders to the file-local statics that Rust
   declares private at handlers.rs:45, :54 and :778, and each measured 0
   references outside src/ability/cost.c (bash tools/zz_refs.sh <name>).
   rb_cost_has_skip_prompt carried a tombstone here already, on the grounds that
   deleting the exported spelling "changes nothing else" -- true of the
   DEFINITION, not of the DECLARATION: a prototype that outlives its definition
   is a link error, and a forwarder that outlives its only caller is not API.
   bash tools/zz_proto.py re-runs the whole cross-check against every .o in the
   tree; bash tools/zz_nm.sh <name> re-checks a single symbol. */
int rb_pay_cost_change_state(GameState *g, int actor, const AbilityEffect *cost,
                             int host_cid, int is_activation);
int rb_effect_place_energy_under_member_non_optional(GameState *g, int actor, const AbilityEffect *e);
void rb_move_execute_move_cards(GameState *g, int actor, AbilityEffect *e);

/* ── Compound / sequential / conditional execution (engine/src/ability/compound.rs) ── */
/* Mirror compound.rs::execute_sequential_effect. `eff` is the sequential effect; its
   children are the action list (the Rust `compound.actions`). A trailing
   repeat_procedure child is treated as the repeat marker (repeat_max = repeat_limit+1). */
int rb_compound_sequential(GameState *g, int actor, const AbilityEffect *eff, int host_cid);
/* Mirror compound.rs::route_conditional_branch — pick the branch index (0/1) for a
   conditional_alternative whose condition has been evaluated. */
int rb_compound_route_branch(const GameState *g, int actor, const AbilityEffect *eff);
/* Mirror compound.rs::execute_conditional_alternative. branch<0 → route via the
   effect's own condition; branch 0 = consequent (alternative_effect), 1 = alternate. */
int rb_compound_conditional_alternative(GameState *g, int actor,
                                          const AbilityEffect *eff, int branch, int host_cid);
/* Mirror compound.rs::execute_conditional_on_result. */
/* QA Q343/Q345: a waived cost is not a paid one, so a follow-up gated on the
   cost being paid does not fire. */
int rb_compound_conditional_on_result(GameState *g, int actor,
                                        const AbilityEffect *eff, int host_cid);
/* Mirror compound.rs::execute_conditional_on_optional. `taken`: -1 = no result yet
   (emit choice, headless auto-skips), 0 = not paid, 1 = paid. */
/* QA Q92/Q217: an optional cost is paid in full or not at all; an "any number"
   cost paid with 0 cards still counts as paid. */
int rb_compound_conditional_on_optional(GameState *g, int actor,
                                          const AbilityEffect *eff, int taken, int host_cid);
int rb_compound_choice_string(const AbilityEffect *eff, const char *choice);
int rb_compound_choice_action(GameState *g, int actor, const AbilityEffect *eff,
                              int choice_idx, int host_cid);
void rb_compound_save_remaining(GameState *g, int remaining_count);
/* handle_choice_string_selection (compound.rs) — picks a string option;
   if it names a heart color the choice is recorded as a prohibition. */
int rb_compound_handle_choice_string_selection(GameState *g, int actor,
                                               const char *selected,
                                               const char **options, int n_options);
/* handle_choice_string_store (compound.rs) — stores the chosen string value
   in the queue entry (choice_result / resume_draw_ctype) for later use
   (mirrors ConditionalChoice::Str in the Rust port). */
int rb_compound_handle_choice_string_store(GameState *g, int actor,
                                           const char *selected,
                                           const char **options, int n_options);

/* ── Ability resolver frontend (engine/src/ability/resolver.rs) ── */
typedef struct AbilityInfo {
    int cid;            /* card id */
    int ability_idx;    /* index within card's abilities */
    const char *trigger;
} AbilityInfo;
const RbChoice *rb_resolver_get_pending_choice(const GameState *g);
int  rb_resolver_pending_choice(const GameState *g);
int  rb_resolver_current_ability_is_activation(const Ability *ab);
const char *rb_resolver_zone_for_card(const GameState *g, int card_id);
int  rb_resolver_use_limit_reached(const GameState *g, int card_id,
                                    int ability_index, int use_limit);
int  rb_can_activate_effect(const GameState *g, int actor,
                             const AbilityEffect *eff, int host_cid);
int  rb_resolver_trigger_infos(const GameState *g, int actor, const char *trigger,
                                AbilityInfo *out, int max);
int  rb_resolve_ability(GameState *g, int actor, const Ability *ab,
                        int ability_idx, int host_cid, int *resolved);
int  rb_resolver_card_matches_type(int cid, const char *filter);
int  rb_resolver_card_matches_cost_limit(int card_id, int cost_limit, const char *op);
void rb_resolver_store_pending_choice(GameState *g);
void rb_resolver_fmt_card(int cid, char *out, size_t out_sz);
const char *rb_resolver_fmt_ids(const int *ids, int n);

/* ── resolver.rs: condition-verdict cache + verdict-buffer drains ──
   The string-keyed entry points. resolver.rs caches a condition's boolean
   verdict per queue entry so a repeated `cache`-flagged condition is evaluated
   once (cached_condition_verdict / store_condition_verdict), and drained into
   the log buffer (push_verdict / drain_verdicts / drain_verdicts_since).
   Previously resolver.c declared the last three locally and the tests
   re-declared all five, so no single authoritative signature existed. */
/* Returns 1 on a cache hit and writes *result; returns 0 on a miss. */
int  rb_resolver_cached_condition_verdict(const GameState *g, int actor,
                                          const char *cond_text, int *result);
/* Store/replace the cached verdict for `cond_text` on the current queue entry. */
void rb_resolver_store_condition_verdict(GameState *g, int actor,
                                         const char *cond_text, int result);
/* Drain the whole verdict buffer, and the entries since a buffer-length snapshot. */
void rb_resolver_drain_verdicts(GameState *g);
void rb_resolver_drain_verdicts_since(GameState *g, int snapshot);
void rb_resolver_push_verdict(GameState *g, const char *text, const char *kind, int passed);

/* ── choice.rs public API (complete translation, engine_c/src/ability/choice.c) ── */
int  rb_resolver_resume_execution(RbAbilityResolver *self);
int  rb_resolver_resume_execution_with_ctx(RbAbilityResolver *self, void *ctx);
int  rb_resolver_resume_pending_actions(RbAbilityResolver *self);
int  rb_resolver_finalize_choice(RbAbilityResolver *self);
int  rb_resolver_finalize_choice_with_ctx(RbAbilityResolver *self, void *ctx);
void rb_resolver_reveal_selected_looked_at(GameState *g, const int *indices, int n_indices);
int  rb_resolver_handle_select_card(RbAbilityResolver *self, GameState *g, const char *selected);
int  rb_resolver_handle_hand_selection(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_reveal_selection(RbAbilityResolver *self, GameState *g,
                                          const RbSelectionContext *ctx, const char *selected);
void rb_resolver_handle_revealed_cards_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected);
void rb_resolver_handle_success_live_zone_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected);
void rb_resolver_handle_entry_cost_reveal(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_looked_at_selection(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_stage_selection(RbAbilityResolver *self, GameState *g,
                                      const RbSelectionContext *ctx, const char *selected);
void rb_resolver_handle_discard_selection(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_heart_color_selection(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_choice_condition(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_conditional_optional(GameState *g, const char *selected);
void rb_resolver_handle_draw_any_number(GameState *g, const char *selected);
void rb_resolver_handle_order_selection(GameState *g, const char *selected);
void rb_resolver_handle_primary_alternative(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_position_destination(RbAbilityResolver *self, GameState *g, const char *selected);
void rb_resolver_handle_double_baton_touch(GameState *g, const char *selected);
int  rb_resolver_handle_position_change_choice(RbAbilityResolver *self, GameState *g,
                                               const char *choice_card_no, const char *selected);
void rb_resolver_handle_heart_selection(RbAbilityResolver *self, GameState *g, int count,
                                         const char *const *colors, int n_colors);
void rb_resolver_handle_select_target(RbAbilityResolver *self, GameState *g,
                                      const char *target, const char *selected);
void rb_resolver_execute_selected_cards_from_zone(RbAbilityResolver *self, GameState *g,
                                                   const char *zone, const int *indices, int n_indices,
                                                   const char *card_type, int cost_limit,
                                                   const char *cost_limit_op, int cost_total,
                                                   const char *cost_total_op, const char *group,
                                                   const char *const *characters, int n_characters,
                                                   const char *target_player_id);
void rb_resolver_handle_energy_zone_selection(GameState *g, int actor, const int *indices, int n_indices, const char *destination);
void rb_resolver_handle_select_cards_looked_at(RbAbilityResolver *self, GameState *g,
                                                const int *indices, int n_indices,
                                                const char *destination, int discard_remaining);
void rb_resolver_move_non_selected_hand_to_deck_bottom(GameState *g, const char *target_player,
                                                        const int *snapshot, int snapshot_n);
void rb_resolver_build_reprompt(RbAbilityResolver *self, GameState *g);
int  rb_resolver_build_reprompt_full(RbAbilityResolver *self, GameState *g, const RbSelectionContext *ctx,
                                      const char *zone, int count, const char *en, const char *ja,
                                      int allow_skip, const int *filtered, int n_filtered,
                                      const char *tpid, int cost_total, const char *cost_total_op);
int  rb_resolver_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int budget);
int  rb_resolver_filter_discard_by_budget_full(RbAbilityResolver *self, GameState *g,
                                                int cost_total, const char *cost_total_op,
                                                int *out_remaining, int *out_indices, int max_out);
void rb_resolver_handle_selection_epilogue(RbAbilityResolver *self, GameState *g);
void rb_resolver_apply_effect_modification(RbAbilityResolver *self, GameState *g,
                                            void (*modifier)(AbilityEffect *));
void rb_resolver_clear_choice_meta(RbAbilityResolver *self);
void rb_resolver_clear_choice_state(RbAbilityResolver *self);
int  rb_resolver_clear_choice_state_and_resume2(RbAbilityResolver *self);
void rb_resolver_reschedule_pending_choice(GameState *g);
void rb_set_chosen_target(AbilityEffect *e, const char *target);
void rb_choice_set_bilingual_descriptions(RbChoice *ch, const char *en, const char *ja);
int  rb_gained_ability_index(int ability_idx);
const char *rb_choice_description_ja(const RbChoice *ch);
int  rb_choice_allow_skip(const RbChoice *ch);
const char *rb_ability_error_to_string(int err);

/* ── Auto-trigger engine + ability use tracking (core/game_state/abilities.rs) ── */
int  rb_ability_matches_trigger(const Ability *ab, const char *trigger);
void rb_record_ability_use(GameState *g, int cid, int idx);
int  rb_collect_constant_hand(const GameState *g, int actor, AbilityEffect *out, int max);
int  rb_collect_live_modifiers(const GameState *g, int actor, AbilityEffect *out, int max);
int  rb_trigger_auto_abilities(GameState *g, int actor, const char *trigger);
int  rb_trigger_auto_abilities_for_movement(GameState *g, int pl);
int  rb_trigger_auto_abilities_for_player_with_event(GameState *g, int pl, const int *moved_cards, int n_moved, int position_change, int energy_placed);
int  rb_trigger_auto_abilities_for_player(GameState *g, int pl);
int  rb_queue_yell_auto_abilities(GameState *g, int pl);
void rb_trigger_each_time_for_member(GameState *g, int pl, const char *trigger_substring, int member_card_id);
void rb_trigger_auto_abilities_for_movement_current(GameState *g);
int  rb_post_completion_event_scan(GameState *g, int pl, int completed_key,
                                   const int16_t *moved, int n_moved);
void rb_selection_enter(GameState *g, int idx);
/* Mirror live.rs::determine_winners — who placed a live this turn (score-tie → both). */
void rb_determine_live_winners(const GameState *g, int *p1_won, int *p2_won);
int  rb_process_player_abilities(GameState *g, int pl);
int  rb_apply_ability_effects(GameState *g, int actor, const Ability *ab, int host_cid);
int  rb_opponent_id(int pl);
int  rb_distinct_stage_groups(const GameState *g, int pl);
uint64_t rb_opp_cause_key(uint32_t num_key, int moved_card_id, uint16_t seq);
int  rb_can_place_card_in_zone(const GameState *g, int cid, const char *zone);
void rb_clear_movement_tracking(GameState *g);
void rb_process_with_completed_key(GameState *g, int key);
int  rb_ability_uses_used(const GameState *g, int cid, int idx);
int  rb_ability_has_remaining_uses(const GameState *g, int cid, int idx);
int  rb_resolve_target_player(const GameState *g, const char *target);

/* ── Ability Queue Entry Accessors (GameState entry_* methods) ── */
/* The three pointer-returning accessors below decode into the current entry
   resolver's RbResolverTrees.entry (P2 step 8): one cached decode per
   resolution, keyed by the entry's (card_id, ability_idx), owned for the whole
   resolution and released with the resolver. A returned pointer is never a
   dangling pointer into freed memory and stays valid for the whole resolution
   (no ring-wrap invalidation). Prefer the copy-out variants below, which hand
   the caller ownership and no lifetime coupling. */
const AbilityEffect *rb_entry_effect(const GameState *g);
const AbilityEffect *rb_entry_cost(const GameState *g);
const char *rb_entry_destination(const GameState *g);
/* Copy-out: `out` receives a freshly decoded Ability the CALLER owns; release it
   with rb_free_ability(out) (safe on a zeroed/failed result). Returns 1 when
   the current entry decoded. No shared state, no lifetime limit. */
int rb_entry_ability_copy(const GameState *g, Ability *out);
/* Copy-out for the destination string; writes "" and returns 0 when the current
   entry has no destination (or no current entry). */
int rb_entry_destination_copy(const GameState *g, char *buf, size_t buf_len);
int rb_entry_has_pending_choice(const GameState *g);
int rb_get_pending_choice_player_id(const GameState *g);
const int16_t *rb_entry_trigger_moved_cards(const GameState *g, int *out_count);
int  rb_entry_has_trigger_moved_snapshot(const GameState *g);
int rb_entry_snapshot_last_energy_placed_by_effect(const GameState *g);
const char *rb_entry_snapshot_last_energy_placed_by_player(const GameState *g);
int rb_entry_snapshot_last_area_move_card_id(const GameState *g);
const char *rb_entry_snapshot_last_area_move_by_player(const GameState *g);

/* ── Constant ability lookup ── */
const AbilityEffect *rb_resolve_constant_ability(const GameState *g, int card_id, int ability_idx);

/* ── Cost reduction ── */
int rb_effective_activation_cost(const GameState *g, int actor, const AbilityEffect *cost);
int rb_effective_activation_cost_for(const GameState *g, int actor, const AbilityEffect *cost, int groups_on_stage);

/* ── Loop detection ── */
void rb_reset_loop_detection(GameState *g);
int rb_is_loop_detected(const GameState *g);

void rb_exclusion_add(GameState *g, int card_id);
int rb_try_create_success_replacement_choice(GameState *g, int card_id, int player_pl);
int rb_move_maybe_prompt_success_replacement(GameState *g, int actor, int card_id,
                                              const char *dest, const char *target);
void rb_handle_success_replacement_choice(GameState *g, int player_pl,
                                          int original_card_id,
                                          int selected_discard_index,
                                          int accepted);

/* ── Replacement effects (stubs) ── */
void rb_add_replacement_effect(GameState *g, int card_id, int player_id, const char *original_event, const AbilityEffect *replacement_effects, int n_replacement, int is_choice_based);
void rb_reset_replacement_effect_flags(GameState *g);
void rb_mark_replacement_effect_applied(GameState *g, int card_id);
/* rules.c: the body table behind RbReplacementEffect.body_index and the two
   halves of replacement.rs (run before dispatch, register on effect_type). */
int rb_rules_park_replacement_body(GameState *g, const AbilityEffect *body);
int rb_rules_run_replacement_effects(GameState *g, int actor, const AbilityEffect *e);
int rb_rules_register_replacement_effect(GameState *g, const AbilityEffect *e);
int rb_rules_apply_pending_replacement(GameState *g, int accept, int actor);

/* ── Turn/live state reset ── */
void rb_set_opponent_live_success(GameState *g, int no_excess_heart);
void rb_reset_change_flags(GameState *g);

/* ── Choice context injection (stub) ── */
void rb_inject_choice_ability_context(GameState *g, char *json_buf, size_t buf_sz);

/* ── AbilityRef (engine/src/ability/ability_store.rs) ──
    A lightweight handle to an ability stored in the bytecode blob.
    RbAbilityRef carries a uint16_t bytecode index. Call rb_ability_ref_resolve()
    to decode (with a per-slot lazy cache mirroring Rust's OnceLock<Arc<Ability>>).
    The returned pointer is static-storage; do NOT free it. There is no flush
    step: the cache lives for the process lifetime, mirroring Rust. */
typedef struct {
    uint16_t idx;
} RbAbilityRef;

RbAbilityRef rb_ability_ref_index(uint16_t idx);
uint16_t      rb_ability_ref_idx(const RbAbilityRef *ref);
const Ability *rb_ability_ref_resolve(const RbAbilityRef *ref); /* cached decode */
int           rb_ability_ref_decode(const RbAbilityRef *ref, Ability *out); /* write to out */
const Ability *rb_ability_ref_to_arc(const RbAbilityRef *ref); /* legacy alias for resolve */
/* rb_ability_ref_flush / rb_ability_ref_flush_slot were REMOVED 2026-10-02
 * (definitions deleted from src/ability/ability.c; Rust's AbilityStore has no
 * release step because its OnceLock<Arc<Ability>> entries live for the process
 * lifetime). Do NOT re-add their declarations. */
int           rb_ability_ref_cache_size(void);                  /* populated slots (diagnostic) */

/* ── Misc effect handlers (engine/src/ability/effects/misc.rs) ── */
int rb_execute_misc_effect(GameState *g, int actor, const RbPlayer *self,
                           const AbilityEffect *e, int *resolved);
/* Same dispatch, but carrying the resolving card id (Rust `activating_card`) so
   handlers that grant per-card resources / read "this member" attribute correctly. */
int rb_execute_misc_effect_ex(GameState *g, int actor, const RbPlayer *self,
                              const AbilityEffect *e, int host_cid, int *resolved);
/* Mirror misc.rs::handle_both_targets — run a target="both" effect for self then
   opponent. Returns 1 when the effect was fully handled ("both" target), else 0. */
int rb_misc_handle_both_targets(GameState *g, int actor, const AbilityEffect *e);
/* Formation-change plan entry — mirrors AbilityResolver.formation_plan
   ((member_id, destination) pairs collected while the player assigns areas).
   dest_area < 0 means "not assigned yet". */
/* RbFormationSlot defined above RbResolverState (R3d). */
/* Mirror misc.rs::compute_valid_position_destinations — writes the valid stage
   area indices (0 left / 1 center / 2 right) into out_areas; returns the count. */
int rb_misc_position_destinations(const GameState *g, int actor, const AbilityEffect *e,
                                  int host_cid, const RbFormationSlot *plan, int n_plan,
                                  int *out_areas, int max);
/* Mirror misc.rs::finalize_formation_change — apply every planned move as one
   atomic stage permutation. Returns the number of members that changed area. */
int rb_misc_finalize_formation_change(GameState *g, int actor,
                                      const RbFormationSlot *plan, int n_plan);
/* Mirror misc.rs::execute_position_change_with_destination — move the effect's
   member (source_position / target_member card_no / this_member) to `destination`
   ("same_area" = no-op, "front" = mirrored area per Rule 4.5.7). */
/* Rule 11.11: position change moves the member to a different area; 11.11.2
   swaps a member already there. */
int rb_position_change_with_destination(GameState *g, int actor, const AbilityEffect *e,
                                         const char *destination, int host_cid);
/* selection.area (Rust ability/choice/position.rs:445-452): the area a prior
   area_select answer stored, taken (and cleared) by the position_change step
   that consumes it. Returns 1 when an area was pending. */
int rb_selection_area_take(GameState *g, char *out, size_t outsz);
const AbilityEffect *rb_selection_area_step(GameState *g);
void rb_choice_set_discard_order_any(GameState *g, int v);
void rb_order_prompt_set_to_bottom(GameState *g, int v);

/* ── types.rs: ArcStr serialize/deserialize ──
     Mirrors ArcStr serde impl (C strings are already owned heap values). */
char *rb_arcstr_serialize(const char *s);
void rb_arcstr_deserialize(char *s);

/* ── types.rs: Phase::label_jp ──
     Japanese phase labels for bilingual frontend rendering. */
const char *rb_phase_label_jp(int phase);

/* ── types.rs: EffectData accessors ──
     Mirrors EffectData enum methods on the full RbEffectData tagged union. */
int rb_effect_data_items(const RbEffectData *d, RbCardEffectItemRef **out_items, size_t *out_n);
int rb_effect_data_is_p1(const RbEffectData *d, bool *out_is_p1);
int rb_effect_data_old_value(const RbEffectData *d, uint8_t *out_old_value);
int rb_effect_data_count(const RbEffectData *d, uint8_t *out_count);
int rb_effect_data_color(const RbEffectData *d, const char **out_color);
int rb_effect_data_amount(const RbEffectData *d, int16_t *out_amount);
int rb_effect_data_card_id(const RbEffectData *d, int16_t *out_card_id);
int rb_effect_data_clone(const RbEffectData *source, RbEffectData *out);
void rb_effect_data_free(RbEffectData *d);
const char *rb_turn_phase_display(RbTurnPhase phase);
const char *rb_phase_display(RbPhase phase);

/* ── types.rs: ZoneId::equivalent / matches_source ──
     Zone aliasing for rule-purpose equivalence and zone-change condition matching. */
int rb_zone_equivalent(RbZoneId a, RbZoneId b);
int rb_zone_matches_source(RbZoneId zone, const char *source);

/* ── types.rs: ZoneId::as_str ──
     Converts a ZoneId enum to its wire string. Returns NULL for Unknown. */
const char *rb_zone_id_as_str(RbZoneId z);
/* ── types.rs: ZoneId::from_str ──
     Parse a wire string (incl. "ステージ" alias) into a ZoneId. */
RbZoneId rb_zone_id_from_str(const char *s);

/* ── modifiers.rs: record_card_appearance source conversion ──
     RbZoneId -> the movement-side RbZone used by rb_record_card_appearance,
     the inverse of the table rb_get_card_appearance_source is read through.
     Returns -1 for a zone RbZone cannot name (Rust's empty source string). */
int rb_zone_id_to_movement_zone(RbZoneId zid);

/* ── types.rs: ZoneId::from_ability_zone / to_ability_zone ──
     Convert between ability::enums::Zone and core::types::ZoneId.
     to_ability_zone returns 0 on success, -1 if no mapping exists (Option::None). */
RbZoneId rb_zone_id_from_ability_zone(RbAbilityZone ability_zone);
int rb_zone_id_to_ability_zone(RbZoneId z, RbAbilityZone *out_ability_zone);

/* ── types.rs: EffectType::as_str ──
     Converts an RbEffectType enum to its wire string. */
const char *rb_effect_type_as_str(RbEffectType t);

/* ── card.rs: Card::get (score accessor) ──
     Mirrors Card::get_score — returns the printed score for a card. */
/* ── game_modifiers.rs: ModifierEntry::total ──
      Mirrors ModifierEntry::total — returns set + additive combined. */
int rb_modifier_total_entry(const RbModifierEntry *e);

/* ── types.rs: Constants ─────────────────────────────────────────────── */
extern const char *RB_PAY_SKIP_TARGET;

/* engine/src/ability/types.rs:379-392 —
 *     /// Ability-index offset addressing RUNTIME-GAINED abilities instead of
 *     /// printed card abilities. Encoded as `GAINED_ABILITY_INDEX_BASE +
 *     /// gained_idx` in every (card_id, ability_index) pair that outlives the
 *     /// resolution that produced it — constant scans, trigger scans, and queue
 *     /// entries all share this single encoding.
 *     pub const GAINED_ABILITY_INDEX_BASE: usize = 10_000;
 *
 * THIS IS THE ONE BASE. A gained ability is addressed as
 * RB_GAINED_ABILITY_INDEX_BASE + gained_idx and nowhere else; every producer
 * (queue_gained_trigger, rb_collect_constant_ids_for, the gain_ability_from_source
 * bridge in rb_trigger_auto_ability) and every consumer (rb_resolve_constant_ability,
 * the live-success enqueue branch in rb_trigger_live_success_faithful,
 * rb_gained_ability_index) tests against this one macro. There must never be a
 * second, translation-unit-private copy of the value: the port once had
 * `GAINED_ABILITY_INDEX_BASE 0x8000` private to game_state_abilities.c beside
 * this 10000, and the two index spaces did not intersect, so a pair minted on
 * one side was unreadable on the other.
 *
 * The derived index must also stay < the base (RB_GAINED_PER_SLOT is 4, far
 * below it), which is what makes the `>= base` gained test unambiguous. */
#define RB_GAINED_ABILITY_INDEX_BASE 10000

/* ── types.rs: ChoiceRoute helpers ───────────────────────────────────── */
const char *rb_choice_route_to_str(RbChoiceRouteKind r);
int rb_choice_route_from_str(const char *s, RbChoiceRouteKind *out);
RbChoiceRouteKind rb_choice_route_new(const char *s);
RbChoiceRoute rb_choice_route_from_kind(RbChoiceRouteKind k);
RbChoiceRouteKind rb_choice_route_kind_from_header(RbChoiceRoute r);

/* ── types.rs: RbFullChoice constructors / accessors ─────────────────── */
RbFullChoice *rb_full_choice_new_select_card(const char *zone, const char *description,
                                              int count, int allow_skip);
RbFullChoice *rb_full_choice_new_select_target(const char *target, const char *description,
                                                int allow_skip);
RbFullChoice *rb_full_choice_new_select_position(const char *position, const char *description,
                                                  int allow_skip);
RbFullChoice *rb_full_choice_new_select_heart_color(int count, const char *const *options,
                                                     int n_options, const char *description);
RbFullChoice *rb_repeat_prompt_choice(void);
const char *rb_full_choice_description_ja(const RbFullChoice *ch);
int rb_full_choice_allow_skip(const RbFullChoice *ch);
void rb_full_choice_set_description(RbFullChoice *ch, const char *desc);
void rb_full_choice_set_bilingual(RbFullChoice *ch, const char *en, const char *ja);
void rb_full_choice_set_options(RbFullChoice *ch, const char *const *opts, int n);
void rb_full_choice_set_hc_options(RbFullChoice *ch, const char *const *opts, int n);
void rb_full_choice_set_aa_options(RbFullChoice *ch, const char *const *opts, int n);
void rb_full_choice_set_ls_options(RbFullChoice *ch, const char *const *opts, int n);
void rb_full_choice_to_header(const RbFullChoice *src, RbChoice *dst);
const char *rb_full_choice_to_json(const RbFullChoice *ch, char *buf, size_t buf_sz);
void rb_full_choice_free(RbFullChoice *ch);

/* ── types.rs: ChoiceBuilder ─────────────────────────────────────────── */
RbChoiceBuilder *rb_choice_builder_new(const char *zone, const char *description,
                                        int count, int allow_skip);
RbFullChoice *rb_choice_builder_build(RbChoiceBuilder *b);
void rb_choice_builder_free(RbChoiceBuilder *b);
RbChoiceBuilder *rb_choice_builder_card_type(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_cost_limit(RbChoiceBuilder *b, int v, const char *op);
RbChoiceBuilder *rb_choice_builder_cost_total(RbChoiceBuilder *b, int v, const char *op);
RbChoiceBuilder *rb_choice_builder_cost_values(RbChoiceBuilder *b, const uint8_t *vals, int n);
RbChoiceBuilder *rb_choice_builder_group(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_characters(RbChoiceBuilder *b, const char *const *names, int n);
RbChoiceBuilder *rb_choice_builder_heart_colors(RbChoiceBuilder *b, const char *const *colors, int n);
RbChoiceBuilder *rb_choice_builder_require_all_heart_colors(RbChoiceBuilder *b, int v);
RbChoiceBuilder *rb_choice_builder_name_fragments(RbChoiceBuilder *b, const char *const *frags, int n);
RbChoiceBuilder *rb_choice_builder_destination(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_discard_remaining(RbChoiceBuilder *b, int v);
RbChoiceBuilder *rb_choice_builder_is_select_action(RbChoiceBuilder *b, int v);
RbChoiceBuilder *rb_choice_builder_target_player_id(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_blind(RbChoiceBuilder *b, int v);
RbChoiceBuilder *rb_choice_builder_is_reveal(RbChoiceBuilder *b, int v);
RbChoiceBuilder *rb_choice_builder_picker(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_description_en(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_description_ja(RbChoiceBuilder *b, const char *v);
RbChoiceBuilder *rb_choice_builder_filtered_indices(RbChoiceBuilder *b, const int *indices, int n);

/* ── types.rs: ChoiceResult helpers ──────────────────────────────────── */
RbChoiceResultKind rb_choice_result_kind(const RbChoiceResult *r);
int rb_choice_result_is_skip(const RbChoiceResult *r);
const char *rb_choice_result_kind_to_str(RbChoiceResultKind k);
int rb_choice_result_kind_from_str(const char *s, RbChoiceResultKind *out);
RbChoiceResult *rb_choice_result_new_card_selected(const int *indices, int n);
RbChoiceResult *rb_choice_result_new_skip(void);
RbChoiceResult *rb_choice_result_new_target(const char *target);
void rb_choice_result_free(RbChoiceResult *r);

/* ── types.rs: TriggerEvent ──────────────────────────────────────────── */
void rb_trigger_event_init(RbTriggerEvent *e);
void rb_trigger_event_add_moved(RbTriggerEvent *e, int card_id);
void rb_trigger_event_add_appeared(RbTriggerEvent *e, int card_id, const char *source_zone);
int rb_trigger_event_has_moved(const RbTriggerEvent *e);
int rb_trigger_event_has_appeared(const RbTriggerEvent *e);
int rb_trigger_event_has_position_change(const RbTriggerEvent *e);
int rb_trigger_event_has_energy_placed(const RbTriggerEvent *e);
void rb_trigger_event_copy(RbTriggerEvent *dst, const RbTriggerEvent *src);

/* ── types.rs: EffectSpawnContext ────────────────────────────────────── */
void rb_effect_spawn_context_init(RbEffectSpawnContext *ctx);

/* ── types.rs: StepOutput ────────────────────────────────────────────── */
void rb_step_output_init(RbStepOutput *out);
RbStepOutput *rb_step_output_from_value(int value);
void rb_step_output_merge(RbStepOutput *self, const RbStepOutput *other);
void rb_step_output_add_card(RbStepOutput *out, int card_id);
int rb_step_output_has_cards(const RbStepOutput *out);
int rb_step_output_value(const RbStepOutput *out);
int rb_step_output_accepted(const RbStepOutput *out);
const char *rb_step_output_to_json(const RbStepOutput *out, char *buf, size_t buf_sz);

/* ── types.rs: ValueRef ──────────────────────────────────────────────── */
void rb_value_ref_init_literal(RbValueRef *ref, int value);
void rb_value_ref_init_step(RbValueRef *ref, const char *step_id);
void rb_value_ref_init_accepted(RbValueRef *ref, const char *step_id);
void rb_value_ref_init_offset(RbValueRef *ref, const char *step_id, int offset);
const char *rb_value_ref_kind_str(const RbValueRef *ref);
const char *rb_value_ref_kind_to_str(RbValueRefKind k);
int rb_value_ref_kind_from_str(const char *s, RbValueRefKind *out);
int rb_value_ref_resolve(const RbValueRef *ref, int (*lookup)(const char *, int *, int *, void *),
                          void *lookup_ctx, int fallback);
void rb_value_ref_merge(RbValueRef *self, const RbValueRef *other);
int rb_value_ref_is_literal(const RbValueRef *ref);

/* ── types.rs: ZoneSnapshot ──────────────────────────────────────────── */
RbZoneSnapshot rb_zone_snapshot_make(int hand, int stage, int waitroom,
                                     int energy, int active_energy, int deck);
RbZoneSnapshot rb_zone_snapshot_from_game_state(const GameState *g);

/* ── types.rs: AbilityTraceNode ──────────────────────────────────────── */
RbAbilityTraceNode *rb_trace_node_new(const char *label);
RbAbilityTraceNode *rb_trace_node_with_card(RbAbilityTraceNode *node, const char *card);
RbAbilityTraceNode *rb_trace_node_with_before(RbAbilityTraceNode *node, RbZoneSnapshot before);
RbAbilityTraceNode *rb_trace_node_with_after(RbAbilityTraceNode *node, RbZoneSnapshot after);
RbAbilityTraceNode *rb_trace_node_from_game_state(const char *label, const GameState *g);
int rb_trace_node_add_child(RbAbilityTraceNode *parent, RbAbilityTraceNode *child);
void rb_trace_node_free(RbAbilityTraceNode *node);

/* ── types.rs: EffectPipeline ────────────────────────────────────────── */
RbEffectPipeline *rb_effect_pipeline_new(void);
void rb_effect_pipeline_free(RbEffectPipeline *p);

/* ── types.rs: StepState ─────────────────────────────────────────────── */
/* R7 tombstone: rb_step_state_* (dead, 0 callers) deleted. */

/* ── types.rs: AbilityError ──────────────────────────────────────────── */
void rb_ability_error_format(int err, char *out, size_t out_sz,
                             int p1, int p2, int p3, const char *detail);

/* ── types.rs: ExecutionContext / LookAndSelectStep helpers ──────────── */
const char *rb_exec_context_kind_to_str(RbExecutionContextKind k);
int rb_exec_context_kind_from_str(const char *s, RbExecutionContextKind *out);
const char *rb_las_kind_to_str(RbLookAndSelectStepKind k);
int rb_las_kind_from_str(const char *s, RbLookAndSelectStepKind *out);
RbLookAndSelectStep rb_look_and_select_step_look(int count, const char *source);
RbLookAndSelectStep rb_look_and_select_step_select(int count, int max_per_group);
RbLookAndSelectStep rb_look_and_select_step_finalize(const char *destination, const char *source_zone);

int rb_executor_has_executor(const char *action);
int rb_executor_is_structural(const char *action);
/* Typed twin of rb_executor_is_structural: takes an RbActionType ordinal. */
int rb_executor_is_structural_type(int at);
int rb_executor_execute(GameState *g, int actor, AbilityEffect *effect, int host_cid);
/* rb_execute_effect_via_registry: declaration DELETED 2026-10-04 (body gone
   since 2026-10-02). See the block note above rb_suppress_ability_trigger. */
int rb_translated_execute_gain_ability_effect(GameState *g, int actor, AbilityEffect *effect, int host_cid);
int rb_translated_execute_activate_ability(GameState *g, int actor, AbilityEffect *effect, int host_cid);
int rb_translated_execute_invalidate_ability(GameState *g, int actor, AbilityEffect *effect);
int rb_translated_execute_suppress_ability_trigger(GameState *g, int actor, AbilityEffect *effect);
int rb_translated_execute_set_card_identity_effect(GameState *g, int actor, AbilityEffect *effect, int host_cid);
int rb_translated_execute_gain_ability_from_source(GameState *g, int actor, AbilityEffect *effect, int host_cid);
int rb_execute_custom_effect(GameState *g, int actor, AbilityEffect *effect, const char *action_str);

/* ── Ability description renderer (engine/src/ability/describe.rs) ─────────
 * Ported into src/ability/describe.c. Verified against the real Rust golden
 * test_output/describe_dump.json (936 rows) at 931/936 byte-identical before
 * the vm.c decoder gaps were fixed.
 *
 * OWNERSHIP: every char* returned by rb_desc_effect / rb_desc_cost and their
 * _en/_ja variants is rb_malloc'd — free it with rb_desc_free. The label
 * helpers (rb_desc_zone_label, rb_desc_card_type_label, rb_desc_state_verb,
 * rb_desc_resource_label, rb_desc_duration_label, rb_desc_choice_prompt_
 * templates_en) return BORROWED pointers — a literal or the caller's own
 * string. Never free those. */
void  rb_desc_free(char *s);
char *rb_desc_effect(const AbilityEffect *effect, int ja);
char *rb_desc_effect_en(const AbilityEffect *effect);
char *rb_desc_effect_ja(const AbilityEffect *effect);
char *rb_desc_cost(const AbilityEffect *cost, int ja);
char *rb_desc_cost_en(const AbilityEffect *cost);
char *rb_desc_cost_ja(const AbilityEffect *cost);
char *rb_desc_sequential_cost(const AbilityEffect *const *costs, int n_costs, int choice_index, int ja);
char *rb_desc_sequential_cost_en(const AbilityEffect *const *costs, int n_costs, int choice_index);
char *rb_desc_sequential_cost_ja(const AbilityEffect *const *costs, int n_costs, int choice_index);
const char *rb_desc_zone_label(const char *zone);
const char *rb_desc_zone_label_ja(const char *zone);
const char *rb_desc_card_type_label(const char *ct);
const char *rb_desc_card_type_label_ja(const char *ct);
const char *rb_desc_state_verb(const char *state, int ja);
const char *rb_desc_state_verb_ja(const char *state);
const char *rb_desc_resource_label(const char *resource, int ja);
const char *rb_desc_resource_label_ja(const char *resource);
const char *rb_desc_duration_label(const char *duration, int ja);
const char *rb_desc_duration_label_ja(const char *duration);
void  rb_desc_apply_bilingual(RbFullChoice *ch, const AbilityEffect *effect, int ja_first);
char *rb_desc_translate_choice_prompt_en_to_ja(const char *en); /* NULL == Rust's None */
extern const char *const rb_desc_choice_prompt_templates_en[];
extern const int rb_desc_choice_prompt_templates_en_count;

/* ── Selection-grid renderer (engine/src/choice_renderer.rs) ────────────────
 * NOTE: choice_renderer.rs is the 3DS graphical card-choice-grid front-end
 * built on the PlatformUi trait. It never reads RbChoice; its option list
 * arrives as caller-supplied slices. Ported into
 * src/ability/choice_renderer.c. The UI backend is a NULL-able callback
 * table — an all-NULL table degrades to Rust's text-only default. */
typedef struct RbRendUi {
    void (*clear_screen)(void);
    void (*println)(const char *s);
    void (*swap_buffers)(void);
    void (*poll_input)(void);
    void (*wait_vblank)(void);
    int  (*just_pressed_a)(void);
    int  (*just_pressed_b)(void);
    int  (*just_pressed_l)(void);
    int  (*just_pressed_r)(void);
    int  (*just_pressed_up)(void);
    int  (*just_pressed_down)(void);
    int  (*just_pressed_left)(void);
    int  (*just_pressed_right)(void);
    void (*draw_card_image)(const char *card_no, int x, int y);
    void (*show_board_overlay)(const GameState *gs);
    void (*show_detail_screen)(const char *title, const char *body);
    void (*reset_vram)(void);
    void (*open_start_menu)(void);
} RbRendUi;
int rb_rend_render_card_choice_grid(const RbRendUi *ui, const GameState *gs,
                                    const char *title,
                                    const char *const *items, int n_items,
                                    const char *const *card_nos, int n_card_nos,
                                    int allow_skip,
                                    const unsigned char *dimmed, int n_dimmed);

/* ── Cross-file symbols that exist and are exported but were never declared ──
 * Hoisted here from private externs that several files had been duplicating. */
const RbQueueEntry *rb_queue_get_entry(const GameState *g, int idx);
int rb_heartmap_len(const Card *c, int from, int len);
int rb_heartmap_key_at(const Card *c, int from, int len, int i);
int rb_heartmap_value_at(const Card *c, int from, int len, int i);

/* Repeated cross-module helpers hoisted from per-file externs (P3 step 9).
   Definitions: core/game_state_abilities.c, core/zones.c, choice/choice_position.c,
   core/modifiers.c. Keeping one canonical signature per symbol removes the
   copy-paste drift hazard where a caller could silently disagree with the
   definition. */
int  rb_resolve_master_id(const GameState *g);
int  rb_process_pending_auto_abilities_for_player(GameState *g, int active_seat);
int  rb_check_effect_position(const char *effect_pos, int card_position);
int  rb_order_prompt_begin(GameState *g, int actor, const int *cards, int n,
                           int reverse_pool);
void rb_purge_revealed_snapshot(GameState *g, int card_id);

/* Combined-pool target="both" activation budget (Rust carried flags,
   resolver.rs:371-372, target.rs:147-190, change_state.rs:414/495/769,
   stage_discard.rs:214-219/306-309). */
int  rb_resolver_both_activation_pending_self(const GameState *g);
void rb_resolver_set_both_activation_pending_self(GameState *g, int v);
int  rb_resolver_both_activation_spent(const GameState *g);
void rb_resolver_set_both_activation_spent(GameState *g, int v);

/* ── Core GameState impl (engine/src/core/game_state/mod.rs) ────────────────
 * Ported into src/core/game_state_core.c as 40 rb_gsc_* functions. */
typedef struct { const char *key; int count; } RbGscZoneSnapshot;
#define RB_GSC_ZONE_SNAPSHOT_KEYS 16
int rb_gsc_zone_snapshot(const GameState *g, RbGscZoneSnapshot *out);

/* ── Pending-action ownership helpers ────────────────────────────────────────
 * Defined in src/ability/ability_queue.c and used from other translation
 * units, but were never declared here, so callers were re-declaring them
 * privately. Ownership contract: _owned detaches the batch AND frees it (the
 * caller now owns the returned effects); _repark puts a batch back.
 *
 * CAVEAT worth reading before calling resume: the C entry path ALREADY
 * executes pending_actions, so routing a batch through these from a resume
 * point double-counts. Two faithful implementations were built and both were
 * measured to REGRESS (cce_gaps +8, sequential +7), so this is recorded rather
 * than shipped. See the comment at rb_resolver_resume_pending_actions in
 * src/ability/choice.c. */
int rb_queue_take_pending_actions_owned(GameState *g, AbilityEffect **out, int max_out);
void rb_queue_repark_pending_actions(GameState *g, AbilityEffect *const *actions,
                                     int n, int resume_index);

/* ── Deferred conditional gate (compound.c -> choice.c) ──────────────────────
 * Rust carries this as part of the resolver's in-flight state. C has
 * `g_deferred_conditional_gate` in compound.c, but it is WRITE-ONLY: nothing
 * reads it, so the flag never reaches choice.c's `deferred_conditional_gate`
 * resolver field, and the 「〜したら」 branch never fires. This queue-level
 * carrier is the missing link - one writer (compound.c), one reader
 * (choice.c). Purely additive; no existing field moves. */
/* ── Group-name accessors (util.rs:748-793, card.rs:2462) ───────────────────
 * Rust reads a SINGLE group name from an effect: `group_name()` is
 * `group_names.first()` (card.rs:2462), NOT `any_group` (util.rs:799, a
 * different function). The C had been comparing the whole comma-joined CSV as
 * one token, which matched 0 of 2,639 cards - e.g. "lilywhite,μ's" and
 * "CatChu!,KALEIDOSCORE,5yncri5e!" both matched nothing.
 *
 * These were `static` in util.c while four files carried LOCAL TWINS of the
 * same logic - the same forking hazard that produced three copies of
 * custom.c. Exported so the logic has one home. The `buf`/`bufsz` pair is
 * caller-owned scratch so the scan loops stay allocation-free.
 *
 * NOTE: an equivalence audit over all 2,639 cards x 45 group strings
 * (118,755 pairs) confirmed rb_card_matches_group_str agrees with Rust on
 * every pair, in both directions. It is NOT too permissive. The CSV bug above
 * was a string-equality artefact: a reject-everything filter, which cannot
 * imply permissiveness. */
const char *rb_group_name_first(const char *group_names, char *buf, size_t bufsz);
const char *rb_effect_group_name(const AbilityEffect *e, char *buf, size_t bufsz);
int rb_card_matches_effect_group(const AbilityEffect *e, int card_id,
                                 char *buf, size_t bufsz);
/* Defined once, non-static, in src/ability/util.c. It previously had only
 * file-scope forward declarations in src/ability/util.c and
 * src/ability/effects/move.c; declaring it here lets the four hand-rolled local
 * twins in cost.c / score.c / misc.c / ability_effects.c be deleted. */
int rb_get_selection_indices_filter(const int *cards, int n, const RbCardFilter *filter,
                                    int self_target_only, int activating_card,
                                    int *out_idx, int max);

/* R5 tombstone: `g_deferred_conditional_gate` moved to
   RbResolverState.in_flight.deferred_conditional_gate. */
/* R6: explicit card-movement cause (replaces static depth-counter guessing in move.c). */
typedef enum {
    RB_MOVE_CAUSE_EFFECT = 0,
    RB_MOVE_CAUSE_COST   = 1,
    RB_MOVE_CAUSE_RULE   = 2
} RbMoveCause;

int rb_executor_has_executor_type(int at);

/* ── Raw choice route (Rust `ChoiceRoute::Raw`) ─────────────────────────────
 * RbQueueEntry.choice_route_raw / has_choice_route_raw are the C home of Rust's
 * `entry.choice_card_no = Some(ChoiceRoute::Raw(s))` (queue.rs). Needed because
 * queue.rs:340-345 matches `is_route_opponent` on the PREFIX
 * "position_change:opponent:", which an int tag cannot represent.
 * No-ops when there is no current entry, mirroring Rust's
 * `current_entry_mut()` returning None. Defined in src/ability/ability_queue.c. */
void rb_queue_set_choice_route_raw(GameState *g, const char *raw);

/* ── GameState.wait_immune_members (Rust core/game_state/mod.rs) ─────────────
 * Rust writes this (member, owner) pair list from effects/restriction.rs:191
 * and reads it in change_state.rs:458-467 and :585-599 to suppress a wait that
 * would otherwise apply. C HAS NO SUCH FIELD AT ALL - there is no `immune`
 * symbol anywhere in the tree - so a wait-immunity restriction is silently
 * ignored. Added so the rule can be implemented; it has no writer yet. */
#define RB_WAIT_IMMUNE_MAX 16
typedef struct { int member_cid; int owner_player; } RbWaitImmune;
extern RbWaitImmune g_wait_immune_members[RB_WAIT_IMMUNE_MAX];
extern int g_n_wait_immune_members;

/* Max double-baton pairs a single play candidate can carry. Mirrors the
 * pairs table game_setup.rs:1569 sizes; declared here because the candidate
 * struct below is now visible tree-wide. */
/* A hand member can replace at most (3 choose 2) pairs, each with two
 * placements, so the double-baton table for ONE card is at most 6 rows
 * (game_setup.rs:1569 double_baton_options). */
#ifndef RB_SETUP_MAX_DOUBLE_BATON
#define RB_SETUP_MAX_DOUBLE_BATON 6
#endif

/* ── Setup actions and candidate rows (engine/src/game/game_setup.rs) ─────────
 * These lived INSIDE src/game/game_setup.c, which made them unusable from any
 * other translation unit — no other file could construct an RbSetupAction to
 * pass to rb_setup_execute_action, so that function and seven siblings were
 * uncallable BY CONSTRUCTION. src/turn/phase.c had to mirror the candidate
 * structs field-for-field, which is a divergence hazard. They live here now. */
/* Rule 6.2.1: ROCK/PAPER/SCISSORS_CHOICE and CHOOSE_*_ATTACKER are the
   first-attacker step (6.2.1.4), MULLIGAN_* the mulligan (6.2.1.6) and
   ENERGY_CHARGE the initial energy (6.2.1.7); LIVE_CARD_* are the live card set
   of 8.2, PLAY_MEMBER_TO_STAGE / USE_ABILITY the main phase of 7.7.2 and
   CONCEDE the concession of 1.2.3. */
typedef enum {
    RB_SETUP_ACT_PASS = 0, RB_SETUP_ACT_ROCK_CHOICE, RB_SETUP_ACT_PAPER_CHOICE,
    RB_SETUP_ACT_SCISSORS_CHOICE, RB_SETUP_ACT_CHOOSE_FIRST_ATTACKER,
    RB_SETUP_ACT_CHOOSE_SECOND_ATTACKER, RB_SETUP_ACT_MULLIGAN_HEADER,
    RB_SETUP_ACT_SELECT_MULLIGAN, RB_SETUP_ACT_CONFIRM_MULLIGAN,
    RB_SETUP_ACT_SKIP_MULLIGAN, RB_SETUP_ACT_LIVE_CARD_HEADER,
    RB_SETUP_ACT_SELECT_LIVE_CARD, RB_SETUP_ACT_CONFIRM_LIVE_CARD_SET,
    RB_SETUP_ACT_SKIP_LIVE_CARD_SET, RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE,
    RB_SETUP_ACT_USE_ABILITY, RB_SETUP_ACT_SET_LIVE_CARD,
    RB_SETUP_ACT_FINISH_LIVE_CARD_SET, RB_SETUP_ACT_DRAW_CARD,
    RB_SETUP_ACT_CHOICE_DECISION, RB_SETUP_ACT_CHOICE_SELECT,
    RB_SETUP_ACT_CHOICE_SKIP, RB_SETUP_ACT_CHOICE_OPTION,
    RB_SETUP_ACT_CHOICE_POSITION, RB_SETUP_ACT_ENERGY_CHARGE,
    RB_SETUP_ACT_PASS_REMAINING, RB_SETUP_ACT_CONCEDE, RB_SETUP_ACT_COUNT
} RbSetupActionType;

/* Headless action: only the fields the ENGINE consumes. The display fields
 * Rust carries (description, card_name, card_no, source_ability, base_cost,
 * final_cost, double_baton_pairs, disabled, selected) are menu data and are not
 * reproduced; the decision-relevant costs are reported by the *_candidates()
 * entry points instead. */
typedef struct {
    RbSetupActionType type;
    int has_card_id;
    int card_id;
    int card_indices[RB_MAX_HAND];
    int n_card_indices;
    const char *stage_area;      /* NULL = unset */
    int has_stage_area_index;
    int stage_area_index;
    int use_baton_touch;
    int   ability_index;
    int   has_ability_index;
    int   cost_total;
    int   has_cost_total;
} RbSetupAction;

/* game_setup.c:779 -- the ONE C action dispatcher, the port of
   game_setup.rs::execute_action. Returns 1 on success, 0 on failure. */
int rb_setup_execute_action(GameState *g, const RbSetupAction *a);

/* game_setup.rs:1617-1626 AreaCandidate, minus the display-only existing_member_name. */
typedef struct {
    int slot;                  /* 0=left 1=center 2=right */
    int available;
    int cost;
    int is_baton_touch;
    int existing_member_id;
} RbSetupAreaCandidate;

/* game_setup.rs:320-324 DoubleBatonOption */
typedef struct {
    int area_index[2];
    int placement_area;
    int cost;
} RbSetupDoubleBatonOption;

/* Decision table for one hand member — the rules content of game_setup.rs:1690
 * generate_main_phase_actions. */
typedef struct {
    int card_id;
    int hand_index;
    int card_cost;             /* card.cost.unwrap_or(0) */
    int reduction;
    int effective_cost;        /* card_cost.saturating_sub(reduction) */
    RbSetupAreaCandidate areas[RB_STAGE_SIZE];
    int any_area_available;
    RbSetupDoubleBatonOption pairs[RB_SETUP_MAX_DOUBLE_BATON];
    int n_pairs;
} RbSetupPlayCandidate;

/* One offerable activation — the rules content of game_setup.rs:2078-2348. */
typedef struct {
    int card_id;
    int ability_index;         /* printed, or RB_GAINED_ABILITY_INDEX_BASE+n */
    int from_stage;            /* 1 = stage scan, 0 = discard scan */
    int stage_slot;            /* 0..2 when from_stage, else RB_EMPTY_SLOT */
    int base_cost;             /* AbilityEffect::energy_cost_total */
    int effective_cost;        /* effective_activation_cost_for(.., groups) */
    int groups_on_stage;
    int has_optional_payment;
} RbSetupAbilityCandidate;

/* Mulligan / live-card selection rows (game_setup.rs:1467 and :2353). */
typedef struct {
    int hand_index;
    int card_id;
    int selected;
    int selectable;            /* live-card rows only: false at the limit */
} RbSetupHandCandidate;

/* ── Overflow visibility (log.c / debug.c) ──────────────────────────────────
 * The 32-slot verdict ring and the 256-line trace buffer are DROP-NEWEST with
 * no eviction of the oldest — Rust's buffers are unbounded (log.rs:69 Vec,
 * debug.rs:66 Mutex<Vec<String>>), so no fixed C bound is faithful and neither
 * drop policy is. The honest position is to stop hiding the loss, which is what
 * these counters do. Verified: 200 pushes -> len=32 dropped=168, and the
 * surviving sequence range is [0..31], i.e. the OLDEST is kept.
 * Both [ABILITY_LOG_OVERFLOW] and [AB_DEBUG_OVERFLOW] fire UNGATED on stderr
 * on the first drop of an episode and every 64th after.
 * The four prototypes were missing even though the counters themselves existed;
 * nothing in src/ or tests/ could call them. */
int  rb_log_dropped_count(void);
void rb_log_dropped_reset(void);
int  rb_abdebug_dropped_count(void);
void rb_abdebug_dropped_reset(void);


/* ── engine/src/core/constants.rs:8 numeric helpers ──────────────────────────
 * These are the CANONICAL arithmetic, so no call site should re-spell them.
 * A peer verified all 8 against an inline Rust reference over a 20-point grid
 * plus edge grids (saturation, round-half-away-from-zero on +/-0.5, NaN->0).
 * They had NO prototype here, which is why all 8 had ZERO callers: game_state_core.c
 * worked around the missing `rb_phase_is_live_phase` with a local forward
 * declaration, TWICE (lines 248 and 276). An unprototyped canonical helper is
 * exactly how the ActionType and ZoneId tables drifted, so declare them. */
int rb_score_to_i32(double v);
int rb_score_to_i32_rounded(double v);
uint8_t rb_effective_stat(uint8_t printed, int16_t modifier);
uint8_t rb_overridden_stat(int16_t set, int16_t modifier);
uint8_t rb_floored_cost(uint8_t base, int16_t modifier);
uint32_t rb_count_u32(size_t v);
uint32_t rb_id_u32(int16_t v);
float rb_f32_count(double v);
int rb_phase_is_live_phase(int phase);
int     rb_zone_matches_dest(RbZoneId zone, const char *dest);

/* Card::has_draw_icon (card.rs:4358), consumed by check_card_property
 * (util.rs:1654-1673). Its three siblings are declared nearby; this one was
 * missing, so callers had to invent a local extern. */
int rb_card_has_draw_icon(const Card *c);

/* Rust GameState.rule_log: Vec<String> (core/game_state/mod.rs:605) - a buffer
 * SEPARATE from the 32-slot condition-verdict ring, which drops on overflow.
 * Bound LOG_BOUND_RULE, newest-kept (mod.rs:1602-1606); desktop default 500.
 * Nine functions in core/game_state_core.c are unroutable until this exists -
 * routing them into the verdict ring would evict condition verdicts.
 * The capacity macros live BEFORE GameState, next to RbPositionChangeEvent. */

/* ── game_state_core.c public surface (core/game_state/mod.rs) ────────────────
 * 45 declarations that were implemented and COMPILING in game_state_core.c with
 * no prototype anywhere. Only ONE of the 53 rb_gsc_* symbols was declared in this
 * header, and 6 more had callers only because a caller hand-wrote a local extern
 * (game/game_setup.c:208) - so the file compiled by accident rather than by
 * contract. Signatures are verbatim from game_state_core.c. Audit: AUDIT_core_state.md §7. */

/* RbGscTurnPhase (was game_state_core.c:93-97), MOVED HERE 2026-10-03 so the
 * rb_gsc_current_turn_phase prototype below has a visible type; the local typedef
 * was deleted in the same change, the same pattern as RbGscZoneSnapshot.
 * Deliberately NOT stored as a GameState field: it is fully derivable from
 * g->phase + g->first_attacker + g->second_attacker, and storing it would create a
 * second source of truth that can disagree with the phase machine.
 * RB_PHASE_RPS covers the RPS->first-attacker step, with g->rps_winner holding the
 * outcome. The mapping is total: every C phase has a Rust counterpart. */
/* Rule 7.3.2.1: the two normal phases (先攻通常フェイズ / 後攻通常フェイズ)
   plus the live phase of 7.8; the active player of each is 7.2.1.1-7.2.1.2. */
typedef enum {
    RB_GSC_TP_FIRST_ATTACKER_NORMAL = 0,
    RB_GSC_TP_SECOND_ATTACKER_NORMAL,
    RB_GSC_TP_LIVE
} RbGscTurnPhase;

/* ---- seat identity (game_state_core.c:144-180) ---- */
int         rb_gsc_first_attacker_index(const GameState *g);
int         rb_gsc_second_attacker_index(const GameState *g);
int         rb_gsc_active_player_index(const GameState *g);
RbPlayer   *rb_gsc_active_player(GameState *g);
const RbPlayer *rb_gsc_const_active_player(const GameState *g);
const RbPlayer *rb_gsc_seat_player(const GameState *g, int seat);
RbPlayer   *rb_gsc_seat_player_mut(GameState *g, int seat);
const RbPlayer *rb_gsc_seated_pair(const GameState *g, int me, const RbPlayer **out_opp);
const RbPlayer *rb_gsc_try_player_by_id(const GameState *g, const char *id);
RbPlayer   *rb_gsc_try_player_by_id_mut(GameState *g, const char *id);
int         rb_gsc_seat_index_by_id(const char *player_id);

/* ---- turn / phase (game_state_core.c:185-238) ---- */
int         rb_gsc_is_first_turn(const GameState *g);
RbGscTurnPhase rb_gsc_current_turn_phase(const GameState *g);
int         rb_gsc_phase_invariant(const GameState *g);
int         rb_gsc_can_player_act(const GameState *g, int player_id);
int         rb_gsc_opponent_has_performed(const GameState *g, int my_player_idx);
int         rb_gsc_game_has_ended(const GameState *g);
int         rb_gsc_reject_if_ended(const GameState *g);

/* ---- concede ---- */
int  rb_gsc_concede(GameState *g, int player_id);
int  rb_gsc_concede_both(GameState *g);

/* ---- scoring / cheer by id (game_state_core.c:413-438) ---- */
int  rb_gsc_cheer_count_by_id(const GameState *g, const char *player_id);
void rb_gsc_set_cheer_count_by_id(GameState *g, const char *player_id, int count);
int  rb_gsc_seat_cheer_count(const GameState *g, int seat);
int  rb_gsc_score_bonus_by_id(const GameState *g, const char *player_id);
int  rb_gsc_seat_score_bonus(const GameState *g, int seat);

/* ---- per-turn effect tracking (game_state_core.c:440-503) ---- */
void rb_gsc_clear_effect_tracking(GameState *g);
int  rb_gsc_last_area_move_card_id(const GameState *g);
int  rb_gsc_last_area_move_by_player(const GameState *g);
int  rb_gsc_last_cost_wait_member(const GameState *g);
int  rb_gsc_last_energy_placed_by_effect(const GameState *g);
int  rb_gsc_last_energy_placed_by_player(const GameState *g);
int  rb_gsc_current_ability_source_card_id(const GameState *g);
int  rb_gsc_mulligan_owner_index(const GameState *g);
int  rb_gsc_recently_moved_cards(const GameState *g, int *out, int max);
void rb_gsc_set_recently_moved_cards(GameState *g, const int *cards, int n);
/* The sanctioned orientation WRITE: modifier + the two state-change logs.
   Mirrors GameState::set_orientation (core/game_state/state_changes.rs:113-149);
   use it instead of rb_mods_set_orientation anywhere Rust would record. */
void rb_set_orientation(GameState *g, int card_id, const char *to);
void rb_gsc_push_revealed_card(GameState *g, int card_id);
const char *rb_gsc_player_prefix_id(const GameState *g);

/* ---- snapshots / zones / choices (game_state_core.c:529-711) ---- */
int  rb_gsc_zone_is_private(const char *zone);
int  rb_gsc_resolve_index_any_player(const GameState *g, const char *zone, int idx,
                                     char *out, size_t out_sz);
int  rb_gsc_choice_offered_labels(const GameState *g, const RbChoice *ch,
                                  char *out, size_t out_sz);
int  rb_gsc_choice_option_count(const RbChoice *ch);

/* ── Ability queue (ability_queue.c) ──────────────────────────────────────────
 * These two had file-scope `extern` declarations in their callers, so the file
 * compiled by accident rather than by contract — the same defect that hid 45
 * rb_gsc_* prototypes. rb_queue_is_entry_available was already here at :1890. */
void       rb_queue_clear_completed(GameState *g);
const char *rb_queue_entry_player_id(const GameState *g, int index);
/* Rule 9.5.3.2 ordering prompt for the generic drain: when `pl` has 2+
   executable queue entries, raise SelectAutoAbility over them and return 1
   (defined in src/core/game_state_abilities.c, called from the drain). */
int        rb_queue_try_auto_order_prompt(GameState *g, int pl);

/* ---- logging: these four ALSO need the rule_log member added above ----
 * CORRECTED 2026-10-03. This took NO GameState*, and that was not a faithful
 * extraction — it was the bug. Rust's is a `&mut self` method
 * (core/game_state/mod.rs:1535), so the C form STRUCTURALLY CANNOT reach
 * g->rule_log and had to drop the line. My header note claiming it was "the
 * shared sink" was wrong: a sink with no state has nowhere to sink to.
 * Taking GameState* unblocks ~25 existing rb_log_push_verdict(line,"rule_log",1)
 * call sites into one-token swaps. */
#if !RB_FEAT_RULE_LOG
#define rb_gsc_push_rule_log_fmt(g, ...) ((void)0)
#else
void rb_gsc_push_rule_log_fmt(GameState *g, const char *fmt, ...);
#endif
void rb_gsc_log_entry(GameState *g, const char *text, const char *player_label,
                      int source_card_id, const char *source_card_name,
                      const char *category);
void rb_gsc_push_choice_offered(const GameState *g, const RbChoice *ch);
void rb_gsc_push_choice_resolved(const GameState *g, const RbChoice *ch,
                                 const char *chosen, int skipped);

/* ---- snapshots / traces (game_state_core.c:778-848) ---- */
/* Ensure snapshots[] can hold `need` entries (grows by doubling from
   RB_SNAPSHOT_INIT_CAP, bounded by RB_SNAPSHOT_CAP_MAX when non-zero).
   Returns 1 on success, 0 when the cap/allocation refuses. */
int  rb_gsc_snapshot_reserve(GameState *g, int need);
void rb_gsc_push_performance_snapshot(GameState *g, const RbLiveSnapshot *snap);
void rb_gsc_record_ability_application(GameState *g, int source_card_id,
                                        const char *ability_text,
                                        const char *effect_type,
                                        int target_card_id, int heart_color,
                                        int amount);
/* The audit doc rendered this parameter as `RbTraceNode`; the real type is
 * RbAbilityTraceNode (game_state_core.c:816). The audit's spelling does not
 * compile. See the note above about the rest of the audit's signatures. */
void rb_gsc_print_trace_node(const RbAbilityTraceNode *node, int indent);

/* ── Cluster E entry points, landed 2026-10-03 in src/core/modifiers.c. ────────
 * Declared HERE rather than beside the other rb_mods_* because they all take a
 * `const GameState *`, and GameState is not defined until ~line 1800 — putting
 * them next to rb_mods_get_cost broke 48 translation units at once.
 *
 * Each has 0 PRODUCTION callers today: its call site lives in a file another
 * cluster owns. They are declared because they are correct and reachable, NOT
 * because they are wired — see PARITY_CHECKLIST.md before assuming E9/E10/E11/
 * E12/E16 are closed. Signatures are verbatim from the definitions. */
void rb_record_stage_position_swap(GameState *g, int source_id, int source_index,
                                   int target_id, int target_index);
unsigned rb_mods_count_as_multiple_weight(const GameState *g, int counted,
                                          int counting_card);
unsigned rb_mods_weighted_zone_count(const GameState *g, const int *cards,
                                      int n_cards, const char *card_type,
                                      const char *group_names, int counting_card);
int rb_mods_replacement_appear_wait_applies(const GameState *g, int incoming,
                                           int area_idx);

/* MemberContribution is declared ABOVE RbLiveSnapshot (it is a member of it).
 * Its definition and rationale live with the other live.rs-derived types. */


/* ── live.rs exports that were `static` and are now cross-file (live.c) ─────
 * process_yell_revealed_card_icons is `pub fn` in Rust (live.rs:112) and is
 * called from TWO places there (live.rs:1997 and reyell.rs:160). The C had
 * THREE hand-rolled copies of that one decode - live.c, rules.c:1992
 * `r_yell_icons`, and phase.c:1369 `ptc_yell_had_draw_icon`. The live.c twin is
 * now exported so the other two can be collapsed onto it. Flat out-param form;
 * returns 1 when the card decoded, 0 when the DB lookup misses. */
int rb_process_yell_revealed_card_icons(const GameState *g,
        int cid, int override_color, int total_hearts[8], int *cheer_count,
        int blade_hearts_out[8], int *note_icons_out, int *draw_icons_out);
/* Rust `format!("P{}", digits)` (live.rs:3185-3197), via log_performance_summary
 * (live.rs:1258-1289) - which is called from execute_live_victory_determination. */
void rb_fmt_player_id(const char *id, char *out, size_t sz);


/* Rust `validate_mandatory_cost` (cost/handlers.rs:281). STRICTLY WEAKER than
 * rb_validate_cost, and it exists as a separate function precisely because Rust's
 * two offer sites pass `Some(card_id)` (game_setup.rs:2188 and :2295) - so a
 * mandatory cost is validated against a KNOWN CARD, not against whatever card the
 * actor could otherwise play. The C used rb_validate_cost at game_setup.c:1199,
 * which is the wrong twin. It is strictly weaker, so switching removes refusals:
 * expect movement. It also belongs in turn/actions/mod.rs:558-564 (after
 * activating_card is published, before hand->waitroom). */
/* QA Q56: a cost paid only partially is not paid; an unpayable mandatory cost
   refuses the activation. */
int rb_validate_mandatory_cost(const GameState *g, int actor,
                               const AbilityEffect *cost, int activating_card);


#endif /* RABUKA_INTERNAL_H */
