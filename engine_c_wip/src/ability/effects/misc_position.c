/* misc_position.c — split out of src/ability/effects/misc.c (R3, 2027-01-02):
   the energy-deck-under-member placement, the position-change family and the
   rotation handler. Everything here used to live in one 3,158-line file; this
   is a verbatim move of misc.c:2026-3081 made during the mega-file sweep. */
#include "rabuka_internal.h"
#include "../group_names.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Helpers still owned by misc.c (made non-static for the split). */
int misc_target_player(int actor, const AbilityEffect *e);
void rule_log_activated(const GameState *g, int card_id, const char *label);
void record_movement(GameState *g, int cid);
int stage_swap(GameState *g, int who, int from, int to);

int rb_rules_peek_changed_state_members(GameState *g, int *out, int max);
int rb_rules_take_changed_state_members(GameState *g, int *out, int max);
void rb_rules_record_wait_immune_by_effect(GameState *g, const AbilityEffect *e);
void rb_rules_record_cannot_live_by_effect(GameState *g, int actor, const AbilityEffect *e);
int both_master(const GameState *g, int actor);
void rb_recalc_constants(GameState *g);
void rb_trigger_auto_abilities_for_movement_current(GameState *g);
int rb_misc_handle_both_targets(GameState *g, int actor, const AbilityEffect *e);
/* ─────────────────────── h_place_energy_under_member ────────────────────────── */
/* Shared energy_deck -> under_member placement (Rust energy.rs:406-478):
   eligible = stage members matching group_names; if more than one, ask WHICH
   member (SelectCard) and park the effect with
   StageSelectIntent::PlaceEnergyDeckUnder (:442-466), answered in choice.c;
   otherwise place `count` cards from the TOP of the energy deck under the
   single eligible member (:467-477, Bag::draw is index 0).

   Rule 5.10.1: an energy card placed under a member moves into that member's
   area and is stacked under it (4.5.5); Rule 4.9.3: several cards leave the
   energy deck one at a time, as the loop below does. */
static int place_energy_deck_under_member(GameState *g, int who,
                                         const AbilityEffect *e, int count)
{
    RbPlayer *P = &g->p[who];
    /* Resolve the count through the shared dynamic-count reader: the effect
       carries its dynamic fields as extras (type/count_type/reference/...),
       NOT a literal "dynamic_count" key, so the old `if(rb_effect_extra(e,
       "dynamic_count"))` gate never fired and 「under_count + 1」 placed 1.
       rb_effect_count is Rust's dynamic_count_any-or-count fallback
       (dynamic_count.rs resolve_dynamic_count). */
    count = rb_effect_count(g, who, g->activating_card, e, 0);
    /* energy.rs:429-431 — an empty energy deck returns BEFORE any target
       resolution: no member prompt is offered for a card that cannot move. */
    if (P->energy_deck.n == 0) return 1;
    const char *grp = rbe_group_names_str(e);
    int eligible[RB_STAGE_SIZE]; int ne = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (P->stage[i] != RB_EMPTY_SLOT) {
            if (grp && !rb_card_matches_group_str(P->stage[i], grp)) continue;
            eligible[ne++] = i;
        }
    if (ne == 0) return 1;
    if (ne > 1) {
        rb_emit_choice(g, who, RB_CHOICE_SELECT_CARD, "stage", "member_card",
                       1, 0, NULL);
        if (grp && *grp)
            rb_choice_set_str(&g->queue.pending.filter_group, grp);
        rb_choice_set_str(&g->queue.pending.target_player_id,
                 e->target ? e->target : "self");
        rb_choice_set_description(&g->queue.pending,
                                  "Select a member to place energy underneath");
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        rb_resolver_set_resume_eff(g, (AbilityEffect *)e);
        rb_cost_set_stage_select_intent(g, 2);
        return 1;
    }
    int idx = eligible[0];
    for (int i = 0; i < count; i++) {
        if (P->energy_deck.n == 0) break;
        int cid = P->energy_deck.v[0];
        for (int j = 0; j < P->energy_deck.n - 1; j++)
            P->energy_deck.v[j] = P->energy_deck.v[j + 1];
        P->energy_deck.n--;
        rb_stage_place_under_card(P, idx, cid);
    }
    rb_recalc_constants(g);
    return 1;
}

int h_place_energy_under_member_impl(GameState *g, int actor,
                                            const AbilityEffect *e,
                                            int force_non_optional){
    if (rb_debug_enabled("RB_STATE_DEBUG"))
        RB_DEBUG_LOG( "[PLACE_UNDER] h_place src='%s' dst='%s' target='%s' count=%d force_non_opt=%d\n",
                rb_effect_source_str(e) ? rb_effect_source_str(e) : "-", rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "-",
                e->target ? e->target : "-", e->count, force_non_optional);
    int is_opt = !force_non_optional && (e->is_optional || rbe_optional_bool(e));
    int count = e->count>0 ? e->count : 1;
    /* rb_effect_count is the shared dynamic-count reader (Rust
       dynamic_count_any().map(resolve).unwrap_or(count)): the dynamic fields
       live as extras without a literal "dynamic_count" key, so the old
       `if(dyn)` gate silently skipped the resolution. */
    count = rb_effect_count(g, actor, g->activating_card, e, 0);
    if (count < 0) count = 1;
    int any_number = rbe_any_number_bool(e);
    /* R9: the parser stamps the canonical branch shape once on the IR
       (cards/ability_extraction/parser_energy.py); dispatch on the typed
       discriminant and fail closed on a missing/unknown shape like Rust's
       energy.rs execute_place_energy_under_member_impl. */
    int shape = rb_energy_place_shape_from_str(rbe_energy_place_shape_str(e));
    if (shape == RB_EPS_NONE) {
        if (rb_debug_enabled("RB_STATE_DEBUG"))
            RB_DEBUG_LOG("[PLACE_UNDER] missing or unknown parser-stamped energy_place_shape='%s' — refusing\n",
                         rbe_energy_place_shape_str(e) ? rbe_energy_place_shape_str(e) : "(null)");
        return 1;
    }
    int who = actor;
    if(e->target && rb_target_player_is(e->target, RB_TARGET_OPPONENT)) who = actor^1;
    RbPlayer *P=&g->p[who];

    if (shape == RB_EPS_ENERGY_DECK_TO_WAIT){
        for(int i=0;i<count;i++){
            if(P->energy_deck.n==0) break;
            /* Bag::draw is index 0 (core/zones.rs:1196-1206). */
            int cid=P->energy_deck.v[0];
            for(int j=0;j<P->energy_deck.n-1;j++)
                P->energy_deck.v[j]=P->energy_deck.v[j+1];
            P->energy_deck.n--;
            /* Rule 5.2.1: a wait instruction sets the card's orientation; the
               active cards are the pile's prefix, so appending past it is the
               wait state (4.7.3). */
            rb_bag_push(&P->energy, cid);
        }
        return 1;
    }
    /* under_member → empty_area */
    if (shape == RB_EPS_UNDER_MEMBER_TO_EMPTY_AREA){
        const char *tgt = (e->target && *e->target) ? e->target : "self";
        int tp = rb_resolve_target_player(g, tgt);
        if (tp < 0 || tp > 1) return 1;
        RbPlayer *TP = &g->p[tp];
        int has_empty=0;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(TP->stage[i]==RB_EMPTY_SLOT) has_empty=1;
        if(!has_empty) return 1;
        /* energy.rs:367-375 -- source is THIS member's under-cards: find the
           activating card's slot (default centre) and raise no prompt when
           nothing is under it. */
        int pos = 1;
        if (g->activating_card >= 0) {
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (TP->stage[i] == g->activating_card) { pos = i; break; }
        }
        if (pos < 0 || pos >= RB_STAGE_SIZE) pos = 1;
        if (TP->under_cards[pos].n == 0) return 1;
        int need = count>0 ? count : 1;
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"under_member",
                       e->card_type_field[0] ? e->card_type_field : NULL,need,
                       e->is_optional?1:0,"under_member");
        rb_choice_set_str(&g->queue.pending.target_player_id, tgt);
        {
            const char *grp = rbe_group_names_str(e);
            if (grp && *grp)
                rb_choice_set_str(&g->queue.pending.filter_group, grp);
            if (rbe_cost_limit_has(e)) {
                g->queue.pending.cost_limit = rbe_cost_limit_int(e);
                const char *clop = rbe_cost_limit_operator_str(e);
                if (clop && *clop)
                    rb_choice_set_str(&g->queue.pending.cost_limit_op, clop);
            }
        }
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        return 1;
    }
    /* energy_deck → under_member */
    if (shape == RB_EPS_ENERGY_DECK_TO_UNDER_MEMBER){
        if(is_opt){
            rb_emit_choice(g,who,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,1,"pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
            /* Stamp the route on the ENTRY too (Rust's pause_for_choice stores
               choice.route on entry.choice_card_no, queue.rs:303-404; the C's
               emit_pay_skip_gate does the same at cost.c:698-703). Without it
               the accept arm's cost_entry_route_is_optional() test is false and
               an accepted optional placement executed NOTHING. */
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].choice_card_no = RB_ROUTE_OPTIONAL_COST;
            return 1;
        }
        return place_energy_deck_under_member(g, who, e, count);
    }
    /* under_member (general) */
    if (shape == RB_EPS_UNDER_MEMBER_SELECT){
        int all_under = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            all_under += P->under_cards[i].n;
        if (all_under == 0) return 1;
        /* energy.rs:478-493 (UnderMemberSelect): the choice count is
           `all_under.len().min(count)` when not any_number — a fixed cap
           above the number of available under cards must not ask for more
           than exist (pb2-017). */
        int need = any_number ? 0 : (all_under < count ? all_under : count);
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"under_member",
                       e->card_type_field[0] ? e->card_type_field : NULL,need,
                       is_opt?1:0,"under_member");
        /* rb_emit_choice floors count to 1 (choice.c:6120), but Rust keeps 0
           for an any_number Choice -- and stage_discard.rs:126 keys the
           any-number re-prompt on ctx.count == 0. Without this the awakening
           prompt moved exactly one card and stranded the rest
           (parity_under_member awakening_move_all_energy). */
        g->queue.pending.count = need;
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        return 1;
    }
    /* energy_zone → under_member (default body for RB_EPS_ENERGY_ZONE_TO_UNDER_MEMBER) */
    if(P->energy.n==0) return 1;
    {
        /* energy.rs:520-565 -- Rust raises this SelectCard whenever the energy
           zone is non-empty; it does NOT require a member in a particular
           area first. The area is resolved when the ANSWER is applied
           (place_energy_under_member_selected, handlers.rs:1360-1431: the
           activating card's slot, else the moved card's slot, else
           centre/left/right), and an energy that finds no host returns to the
           energy deck (Rule 10.5.4). The C pre-check on stage[area] (area was
           always Centre when the effect names no destination) suppressed the
           prompt whenever the member had just debuted into the VACATED area
           -- parity_cce_gaps i1/i2/i4. */
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"energy","energy_card",
                       count,is_opt?1:0,"under_member");
        /* Carry multiple_targets to the answer: the distribution rule
           (handlers.rs:1368-1385) reads the effect, which the resolver has
           already released by then. */
        g->queue.pending.multiple_targets = rbe_multiple_targets_bool(e) ? 1 : 0;
        if (g->queue.pending.multiple_targets) {
            /* handlers.rs:1468-1497: this member first, then one other stage
               member matching the printed group. Resolved HERE because the
               effect and host are both still in scope; the answer path only
               carries the plan. */
            int this_idx = -1;
            int act = g->activating_card >= 0 ? g->activating_card : g->activating_card;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] == act) { this_idx = i; break; }
            int other = -1;
            const char *grp = rbe_group_names_str(e);
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                if (i == this_idx || P->stage[i] == RB_EMPTY_SLOT) continue;
                if (!grp || !*grp || rb_card_matches_group_str(P->stage[i], grp)) {
                    other = i; break;
                }
            }
            rb_i16vec_clear(&g->queue.pending.under_hosts);
            rb_i16vec_push(&g->queue.pending.under_hosts, this_idx);
            rb_i16vec_push(&g->queue.pending.under_hosts, other);
        }
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        /* energy.rs:535-561 (Rust): BOTH energy states are selectable here, so
           the menu spells the pile out -- the description used to be empty
           (measured A1: description=""). */
        {
            int active_n = P->energy_active;
            if (active_n > P->energy.n) active_n = P->energy.n;
            int waited_n = P->energy.n - active_n;
            char desc_en[192], desc_ja[192];
            snprintf(desc_en, sizeof desc_en,
                     "Choose %d energy card(s) to place under member (active: %d, waited: %d)",
                     count, active_n, waited_n);
            snprintf(desc_ja, sizeof desc_ja,
                     "このメンバーの下に置くエネルギーカードを%d枚選択（アクティブ：%d、ウェイト：%d）",
                     count, active_n, waited_n);
            rb_choice_set_description(&g->queue.pending, desc_en);
            rb_choice_set_description_ja(&g->queue.pending, desc_ja);
        }
        return 1;
    }
}

/* ─────────────────────── h_execute_position_change ─────────────────────────── */
int h_execute_position_change(GameState *g, int actor, const AbilityEffect *e);
/* Defined below with handle_both_targets; the target="both" arm of
   execute_position_change needs the same faithful retargeting clone. */

/* The position-destination prompt emitter for the THREE arms of
   execute_position_change that share one shape.

   Rust raises `Choice::SelectTarget { target: "position|destination", .. }` from
   FOUR places inside execute_position_change, and each stamps the entry's route
   immediately BEFORE, with the raw string naming the move:

     position.rs:151-154  "position_change:{target}:{cur_area}"
     position.rs:273-277  "position_change:{target}:select"
     position.rs:427-431  "position_change:{target}:{position}"

   Those three come through here. The fourth (position.rs:204-208, the literal
   "position_change:opponent:front") keeps its own body, because the C's choice.c
   dispatches that answer off the CHOICE's `target` field rather than off the
   entry's route — see the comment on that arm.

   The route belongs on the ENTRY: queue.rs:340-342 and abilities.rs:2154-2160
   both match `entry.choice_card_no`'s Raw route, which decides the prompt's seat.
   RbQueueEntry.raw_route carries it (typed since R6).

   `route_target` / `route_tail` are the two format! arguments at the matching
   Rust site. Stamping BEFORE the emit matches Rust; the setter no-ops when there
   is no current entry, matching `current_entry_mut()` returning None. */
/* Defined at :2212, below this call site; forward-declared so the entry-minting
 * below can name the ability MASTER the way misc.c:2334 does. */

static int position_destination_prompt(GameState *g, int actor, const AbilityEffect *e,
                                       const char *route_target, const char *route_tail,
                                       const int *opts, int n_opts)
{
    const char *tgt_str = (route_target && *route_target) ? route_target : "self";
    /* THE MISSING ENTRY, and it is the same close misc.c already does at :2348.
     * `rb_queue_set_position_change_route` is a NO-OP when there is no current entry
     * (ability_queue.c:468-469), and Rust's `current_entry_mut()` at
     * position.rs:151 / :273 / :427 is never None because Rust reaches these
     * lines from inside execute_effect, which always runs attached to an entry
     * (queue.rs:311-409 mints a dummy for the Idle state). The C reaches the
     * same line with n_entries == 0 -- the resolver's own RESUME_CAPTURE line
     * reports `cur=0 n=0` on this path -- so the route was silently dropped,
     * the answer arrived with no `position_change` prefix at all, and
     * `explicit_source_pos` stayed NULL.
     *
     * Minting is SAFE here and only here: rb_queue_ensure_current_entry only
     * mints when `cur` is out of range, which is precisely the case where there
     * is nothing behind `cur` to orphan. live.c:1598-1603 records the measured
     * cost of minting UNCONDITIONALLY (10 lines in parity_sequential). */
    {
        int master = both_master(g, actor);
        rb_queue_ensure_current_entry(g, master == 0 ? "p1" : "p2");
    }
    rb_queue_set_position_change_route(g, g->queue.cur,
                                       rb_target_player_from_str(tgt_str), -1, route_tail);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1,
                   e->is_optional ? 1 : 0, "position|destination");
    /* The ordered candidate list Rust's `options: Some(...)` carries. The
       answer is an INDEX INTO THIS LIST (the area_select convention in
       choice.c, rb_resolver_handle_position_change_choice), so the list must
       be the SAME list Rust offered on the prompt — every caller computes it
       from its own arm (position.rs:151-154 / :273-277 / :427-431) and passes
       it in. The old body here recomputed "every area except route_tail" for
       the source-position and this_member arms, which ignored the group /
       exclude_self / exclude_position / source_position filters and so
       resolved the same answer index to a DIFFERENT area than Rust's option
       list (measured: position_change_triggered_grant_blade_to_moved_members
       — offered left+right where Rust offered only right). */
    rb_i16vec_clear(&g->queue.pending.filtered_indices);
    for (int i = 0; i < n_opts; i++)
        rb_i16vec_push(&g->queue.pending.filtered_indices, opts[i]);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
    return 1;
}

/* Declared by choice.c (the resolver-owned selection.area). */
/* rb_selection_area_take / rb_selection_area_step declared in rabuka.h (R3d). */

/* Rule 11.11: position change moves a member to another area; 11.11.2: if the
   destination already holds a member, the two exchange areas. */
int h_execute_position_change(GameState *g, int actor, const AbilityEffect *e){
    int target_is_both = rb_target_player_is(e->target, RB_TARGET_BOTH);
    const char *trigger_type  = rbe_trigger_type_str(e);
    const char *target        = e->target ? e->target : "self";
    const char *target_member = rbe_target_member_str(e);
    if(!target_member) target_member = "this_member";
    const char *pos_param = rbe_position_str(e)
                         ? rbe_position_str(e)
                         : rbe_source_position_str(e);

    /* The stage this call acts on. Rust reads it through
       `gs.resolve_target_player(target)` at every use inside
       execute_position_change (position.rs:129, :332, :361, :417), and
       `target` is the RECURSION's parameter — on the target="both" recursion
       that is "opponent", not the master. Binding P to the raw `actor` made
       every below-the-both arm read the master's stage on the opponent pass.
       That was invisible while the both arm only ever emitted a prompt, but it
       decides the source-position arms now that the branch really recurses:
       PL!SP-bp5-010-* (target="both", source_position="center", NO
       multiple_targets) asks each side to move its own Center member, so the
       opponent pass must look at the OPPONENT's stage. Measured before this
       fix, on test_wien_opponent_center_only: the opponent's choice was never
       raised ("Q223: the opponent owns the destination choice for their center
       member" failed) because the emptiness test at position.rs:419 read P1's
       Center, which is empty. misc_target_player is the same
       resolve_target_player mapping used everywhere else in this file. */
    int tgt_player = misc_target_player(actor, e);
    RbPlayer *P=&g->p[tgt_player];
    if(g->activating_card>=0)
        rule_log_activated(g,g->activating_card,"[[log_position_change]]");

    /* each_time watcher — position.rs:151-154 stamps the triggering member's own
       area as the tail. The member to move is Rust's
       `ability_queue.current_entry().triggering_member_id`
       (position.rs:126-130, execute_each_time_watcher), NOT the activating
       watcher: the watcher is usually a LIVE card (Dancing stars) that is not on
       stage at all, so looking it up in the stage found nothing and the prompt
       was never raised. resume_host/activating_card stay as the fallback for
       entries that carry no triggering member (the pre-existing behaviour).
       Q255: the parsed `position` field belongs to the TRIGGER clause and is
       never read as a source or destination -- the resolver may already have
       left that area. */
    if(trigger_type && !strcmp(trigger_type,"each_time")){
        int tm = -1;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            tm = g->queue.entries[g->queue.cur].triggering_member_id;
        if (tm < 0) tm = rb_resolver_resume_host(g)>=0 ? rb_resolver_resume_host(g) : g->activating_card;
        int cur=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==tm){cur=i;break;}
        if(rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[POS_EACH_TIME] target=%s tm=%d cur=%d act=%d resume_host=%d\n",
                    target, tm, cur, g->activating_card, rb_resolver_resume_host(g));
        if(cur>=0){
            /* position.rs:143-147 — every area except the member's own. */
            int opts[RB_STAGE_SIZE], n_opts = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (i != cur) opts[n_opts++] = i;
            return position_destination_prompt(g, actor, e, target,
                                               cur==0 ? "left" : (cur==1 ? "center" : "right"),
                                               opts, n_opts);
        }
        return 1;
    }
    /* destination already specified */
    const char *dest = rb_effect_dest_str(e);
    if(dest && *dest){
        /* position.rs:204-214. Rust raises SelectTarget{target:"position|destination"}
           and writes "position_change:opponent:front" to the ENTRY. The C instead
           carries that route string in the CHOICE's own `target`, because
           rb_resolver_handle_select_target dispatches the answer on
           `strstr(tgt, "position_change")` (choice.c:3764-3767) and never reads
           the entry's route. That field is therefore load-bearing for the resume:
           normalizing it to "position|destination" sends the answer into
           choice.c:3701-3715, which hardcodes "position_change:self" and moves the
           WRONG side's stage. Measured cost of that normalization:
           parity_trigger_paths s2_pb1_006_opponent_drag_arms_per_move regressed —
           "drag #1 moved the P1 watcher into Center (stage[1]=-1, want 2639)".

           So the literal stays and the entry gets the route as well. The entry
           route is the half Rust needs and choice.c does not read: it is what
           queue.rs:341 / abilities.rs:2159 match to route the prompt's seat.
           Collapsing the C onto the entry's route is a choice.c change, reported
           as a cross-file request rather than made here. */
        if(rb_core_zone_is(dest, RB_CORE_ZONE_FRONT) &&
           rb_target_player_is(target, RB_TARGET_OPPONENT)){
            /* position.rs:270-272 -- the source list is built FIRST and an
               empty one returns Ok(()) with NO choice. The front source list is
               the target stage's occupied areas, so an empty opponent stage
               must ask nothing. Rust twin:
               effects/position/area_move/himeno_debut_opponent_member_moved_to_
               own_front_area_test.rs:127-147 `himeno_front_no_opponent_skill_
               fails` asserts !has_pending_choice. The C raised the prompt
               unconditionally (same defect the `select` arm below fixes at
               :2486). */
            int any_occupied = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (g->p[tgt_player].stage[i] != RB_EMPTY_SLOT) { any_occupied = 1; break; }
            if (!any_occupied) return 1;
            rb_queue_set_position_change_route(g, g->queue.cur, RB_TARGET_OPPONENT, -1, "front");
            rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,
                           e->is_optional?1:0,"position_change:opponent:front");
            rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
            return 1;
        }
        return rb_position_change_with_destination(g,actor,e,dest,g->activating_card);
    }
    /* target_member == select — position.rs:224-288.
     *
     * Rust builds `valid_sources` FIRST and RETURNS `Ok(())` when it is empty
     * (:270-272), so a select with no eligible member raises NO choice and the
     * ability resolves to nothing. The C emitted the prompt unconditionally, so
     * every 「どちらのメンバーを」 on an empty (or fully group/exclude-filtered)
     * stage parked the queue on a question Rust never asked.
     *
     * The list itself (:225-269) is: for each area 0..2 on the target's stage
     * (BOTH seats when the effect names no explicit `target`, only `target`
     * otherwise — :231-240), skip an empty slot, skip the activating card when
     * `exclude_self` (:250-252), skip an area whose occupant matches none of
     * `group_names` (:253-259), and push `"{player_key}:{pos}"` for the
     * seat-agnostic form or the bare `pos` for the explicit one (:261-265).
     *
     * `exclude_self` compares against `gs.activating_card`
     * (position.rs:250), which is condition.rs:94's `activating_card_id` — the
     * host is NOT the right reference and is not used here at all. */
    if(target_member && !strcmp(target_member,"select")){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_2D(char, valid, 8, 24);
        if (!valid) return 0;
#else
        char valid[8][24];
#endif
        int enc[8];
        int nv = 0;
        int has_explicit_target = (e->target && *e->target);
        const char *gn_csv = rbe_group_names_str(e);
        int excl_self = rbe_exclude_self_bool(e);
        int act = g->activating_card;
        for (int side = 0; side < 2 && nv < 8; side++) {
            const char *pkey;
            int who;
            if (has_explicit_target) {
                if (side > 0) break;
                who = tgt_player; pkey = target;
            } else {
                who = (side == 0) ? misc_target_player(actor, e) : (misc_target_player(actor, e) ^ 1);
                pkey = (side == 0) ? "self" : "opponent";
            }
            const RbPlayer *SP = &g->p[who];
            for (int i = 0; i < RB_STAGE_SIZE && nv < 8; i++) {
                int card_id = SP->stage[i];
                if (card_id == RB_EMPTY_SLOT) continue;
                if (excl_self && act >= 0 && card_id == act) continue;
                if (gn_csv && *gn_csv && !rb_card_matches_group_csv(card_id, gn_csv)) continue;
                const char *pos = i == 0 ? "left" : (i == 1 ? "center" : "right");
                if (has_explicit_target) snprintf(valid[nv], sizeof valid[nv], "%s", pos);
                else                    snprintf(valid[nv], sizeof valid[nv], "%s:%s", pkey, pos);
                /* Rust's option strings carry the seat ("opponent:center",
                   position.rs:260-262) and the answer handler splits it back
                   out (choice/position.rs:61-66: modified.target = player
                   prefix, explicit_source_pos = position). The flat C choice
                   has no option strings, so the seat rides the index:
                   area + RB_STAGE_SIZE*seat, the convention
                   rb_resolver_handle_position_change_choice already decodes
                   (choice.c: "sel_seat = sel_area >= RB_STAGE_SIZE"). Without
                   it the seat was lost and the swap ran on the resolver's own
                   stage. */
                enc[nv] = has_explicit_target ? i
                        : i + (rb_target_player_is(pkey, RB_TARGET_OPPONENT) ? RB_STAGE_SIZE : 0);
                nv++;
            }
        }
        if (nv == 0) return 1;      /* position.rs:270-272 */
        /* The member prompt's route carries the FIXED destination on its tail
           ("select:{dest}") because the answer-time entry is a placeholder
           with no effect to read: Rust's fixed-destination arm reads
           modified.position_any() (choice/position.rs:93-96), which the C
           handler cannot do. Only `position` is that fixed destination --
           source_position is a SOURCE for Rust even on a select answer. */
        const char *fixed = rbe_position_str(e);
        char tail[32];
        if (fixed && *fixed) snprintf(tail, sizeof tail, "select:%s", fixed);
        else                 snprintf(tail, sizeof tail, "select");
        /* The option list is exactly valid_sources (position.rs:222-266),
           encoded with the seat for the seat-agnostic form. */
        int r = position_destination_prompt(g, actor, e, target, tail, enc, nv);
        g->queue.pending.count = nv;
        return r;
    }
    /* both target — position.rs:291-317. Rust RECURSES with a cloned effect whose
       target is "opponent", and only recurses again for "self" if that first
       pass left no awaiting choice. Recursing is what makes the arms below
       reachable at all on that pass: the clone's target is a real player, so
       `target_is_both` is false and `target_member` defaults to "this_member".

       The previous C arm collapsed the whole branch into ONE
       position_destination_prompt for the opponent with tail "select". That is
       unreachable as a rotation: it neither recursed nor consulted
       multiple_targets, so EVERY target="both" position_change stopped at a
       prompt. Measured on PL!SP-pb1-003-R (cards/abilities.json ab#0:
       target="both", multiple_targets=true, position="left_side", NO
       `destination` field at all): stage[0] stayed syncrie_a instead of
       syncrie_b, stage[1] held chisato instead of chisato-in-center-per-map,
       and the test's "asks nothing" assertion failed because the prompt WAS
       raised. Rust position.rs:319-326 takes the rotation arm on the recursion
       and rotates both stages with no choice.

       Order note: this arm stays BELOW the destination arm because Rust checks
       destination FIRST (position.rs:190) and reaches the rotation check only
       afterwards (:319). The two conditions cannot both be true for any corpus
       ability — the only target="both" position_change effects are chisato
       (multiple_targets + position, no destination) and PL!SP-bp5-010-*
       (source_position only, no multiple_targets) — so the relative order is
       not observable, and matching Rust's order is the safe choice. */
    if(target_is_both){
        int had_choice_before = g->queue.has_pending;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, for_opponent);
        if (!for_opponent) return 1;
#else
        AbilityEffect for_opponent_buf;
        AbilityEffect *for_opponent = &for_opponent_buf;
#endif
        both_variant_into(e, "opponent", for_opponent);
        h_execute_position_change(g, actor, for_opponent);
        /* position.rs:301-315: the self arm runs immediately when the opponent
           pass raised nothing, and is otherwise PARKED as a pending action to
           run after that answer arrives. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, for_self);
        if (!for_self) return 1;
#else
        AbilityEffect for_self_buf;
        AbilityEffect *for_self = &for_self_buf;
#endif
        both_variant_into(e, "self", for_self);
        if(g->queue.has_pending && !had_choice_before){
            int cur=g->queue.cur;
            int cap = 1 + ((cur>=0 && cur<g->queue.n_entries) ? g->queue.entries[cur].pending_actions_n : 0);
            AbilityEffect **actions = (AbilityEffect **)malloc((size_t)cap * sizeof(*actions));
            if(!actions) return 0;
            int n=0;
            if(cur>=0 && cur<g->queue.n_entries){
                RbQueueEntry *en=&g->queue.entries[cur];
                for(int i=0;i<en->pending_actions_n;i++){
                    AbilityEffect *p=en->pending_actions[i];
                    en->pending_actions[i]=NULL;
                    if(!p) continue;
                    actions[n++]=p;
                }
                en->pending_actions_n=0;
            }
            /* store_pending_actions deep-clones every element itself; hand it
               the stack-built arm directly instead of cloning twice (R4). */
            int stack_at = n;
            actions[n++] = for_self;
            rb_queue_store_pending_actions(g, actions, n);
            for(int i=0;i<n;i++) if(i != stack_at) rb_effect_free(actions[i]);
            free(actions);
            return 1;
        }
        h_execute_position_change(g, actor, for_self);
        return 1;
    }
    /* multiple_targets + position → rotation */
    if(rbe_multiple_targets_bool(e) && pos_param)
        return rb_effect_rotation(g,actor,e);
    /* multiple_targets formation (this_member multiple) — position.rs:328-410.
     *
     * Rust collects every occupied stage slot into `card_ids` and RETURNS
     * `Ok(())` when it is empty (:339-341). It then seeds
     * `formation_plan` with ALL of those members and an EMPTY destination
     * (:346) — which is what drives the zone exclusion in
     * compute_valid_position_destinations (:702-707) for every LATER member —
     * computes the first member's valid destinations, and returns `Ok(())`
     * with the plan CLEARED if that list is empty (:371-374).
     *
     * The C raised the prompt with no emptiness check and no plan at all, so a
     * formation change on a one-member or fully-excluded stage parked the queue
     * on a question Rust never asked. Both guards are reproduced; the plan is
     * computed locally and passed to rb_misc_position_destinations as the
     * claimed-zone set, which is the only consumer the destination list has. */
    if(rbe_multiple_targets_bool(e) && !strcmp(target_member,"this_member")){
        int first_idx = -1;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) { first_idx = i; break; }
        if (first_idx < 0) return 1;              /* position.rs:339-341 */
        RbFormationSlot plan[RB_STAGE_SIZE];
        int np = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) {
                plan[np].member_id = P->stage[i];
                plan[np].dest_area  = -1;          /* position.rs:346 — unassigned */
                np++;
            }
        int areas[RB_STAGE_SIZE];
        int na = rb_misc_position_destinations(g, tgt_player, e, g->activating_card,
                                               plan, np, areas, RB_STAGE_SIZE);
        if (na == 0)
            return 1;                              /* position.rs:371-374 */
        /* The route names the FIRST plan member by card id, which is what the
           answer handler parses back to a plan slot: Rust writes
           "position_change:self:{first_card_id}" at position.rs:378-383 and
           every later prompt repeats it for the next member
           (choice/position.rs:214-219). A literal "this_member" tail never
           resolved (rb_stage_position_index returns -1 for it), so the answer
           fell through to the single-member swap and the plan was never fed. */
        char tail[24];
        snprintf(tail, sizeof tail, "%d", plan[0].member_id);
        /* Option list is exactly compute_valid_position_destinations
           (position.rs:372-373), which keeps the source area when
           multiple_targets is set (:779-787). */
        int r = position_destination_prompt(g, actor, e, target, tail, areas, na);
        g->queue.pending.count = na;
        return r;
    }
    /* source-position branch — position.rs:427-431 */
    if(pos_param && *pos_param){
        int src=rb_stage_position_index(pos_param);
        if(src>=0 && P->stage[src]!=RB_EMPTY_SLOT){
            /* position.rs:422-426 — compute_valid_position_destinations runs and
               an EMPTY list returns `Ok(())`: no choice is raised and the ability
               resolves to nothing. The C raised the prompt regardless, parking the
               queue on a question with no legal answer. */
            int areas[RB_STAGE_SIZE];
            int na = rb_misc_position_destinations(g, tgt_player, e, g->activating_card,
                                                   NULL, 0, areas, RB_STAGE_SIZE);
            if (na == 0)
                return 1;
            int r = position_destination_prompt(g, actor, e, target, pos_param, areas, na);
            g->queue.pending.count = na;
            return r;
        }
        return 1;
    }
    /* generic this_member move of activating card */
    {
        /* position.rs:445-452: a stored area_select answer is the DESTINATION
           of the next destination-less position_change, consumed exactly once
           (`selection.area.take()`). The C applies the swap at the answer site
           (the only frame that survives the prompt) and re-arms the area for
           THIS step (rb_selection_area_step); consuming it here just retires
           the stale answer so the step does not move the member a second time. */
        char stored_area[16];
        /* pending_actions holds deep clones, so s_selection_area_step is an
           arming flag (non-NULL) consumed by this next destination-less
           position_change rather than matched by AST node pointer identity. */
        if (rb_selection_area_step(g) != NULL &&
            rb_selection_area_take(g, stored_area, sizeof stored_area))
            return 1;
        /* position.rs:468-471 — same empty-list early return, ahead of the
           activating card's position lookup. */
        int areas[RB_STAGE_SIZE];
        int na = rb_misc_position_destinations(g, tgt_player, e, g->activating_card,
                                              NULL, 0, areas, RB_STAGE_SIZE);
        if (na == 0)
            return 1;
        int from=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==g->activating_card){from=i;break;}
        int r = position_destination_prompt(g, actor, e, target,
                from>=0 ? (from==0 ? "left" : (from==1 ? "center" : "right"))
                        : "this_member",
                areas, na);
        g->queue.pending.count = na;
        return r;
    }
}

/* ─────────────────────── rb_effect_rotation ──────────────────────────────────
   The ONE rotation executor (Rust execute_rotation, position.rs:1124-1230).
   Reached from the executor's RB_ACTION_ROTATION arm (through
   rb_execute_misc_effect, after the generic target="both" split) and from the
   constant-ability scan in turn/triggers.c. The former state.c copy
   (rb_effect_rotation/_one) is deleted: it omitted the movement events, the
   rule log and the post-move auto scan that Rust does.

   Rule 11.12.1: moving every stage member to another area is a formation
   change; 11.12.2 is why the permutation keeps one member per area (per-area
   flags travel with their cards). Rust loops the target list ("both" ->
   ["self", "opponent"], otherwise the single target) at :1136 and runs the
   tail ONCE after the loop. */
int rb_effect_rotation(GameState *g, int actor, const AbilityEffect *e){
    if(!g||!e) return 0;
    const char *t = (e->target && *e->target) ? e->target : "self";
    int seats[2];
    int n_seats = 0;
    if (rb_target_player_is(t, RB_TARGET_BOTH)) {
        seats[n_seats++] = actor;
        seats[n_seats++] = actor ^ 1;
    } else if (rb_target_player_is(t, RB_TARGET_OPPONENT)) {
        seats[n_seats++] = actor ^ 1;
    } else {
        seats[n_seats++] = actor;
    }
    /* Rotation: left(0)→right(2), center(1)→left(0), right(2)→center(1) */
    const int rot_map[3]={2,0,1};
    for (int si = 0; si < n_seats; si++) {
        int tgt = seats[si];
        RbPlayer *P=&g->p[tgt];
        int snap_cards[RB_STAGE_SIZE];
        /* R10: under_cards are owned growable bags, so the snapshot is a
           zeroed array of handles filled with rb_bag_copy (a plain struct
           copy would alias the player's buffers). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(RbBag, snap_under, RB_STAGE_SIZE);
        if (!snap_under) return 0;
#else
        RbBag snap_under[RB_STAGE_SIZE];
        memset(snap_under, 0, sizeof(snap_under));
#endif
        int snap_wait[RB_STAGE_SIZE];
        for(int i=0;i<RB_STAGE_SIZE;i++){
            snap_cards[i]=P->stage[i];
            rb_bag_copy(&snap_under[i], &P->under_cards[i]);
            snap_wait[i]=P->stage_wait[i];
        }
        for(int i=0;i<RB_STAGE_SIZE;i++){
            P->stage[i]=RB_EMPTY_SLOT;
            rb_bag_clear(&P->under_cards[i]);
            P->stage_wait[i]=0;
        }
        for(int src=0;src<RB_STAGE_SIZE;src++){
            int cid=snap_cards[src];
            if(cid==RB_EMPTY_SLOT) continue;
            int dst=rot_map[src];
            P->stage[dst]=cid;
            rb_bag_copy(&P->under_cards[dst], &snap_under[src]);
            P->stage_wait[dst]=snap_wait[src];
            record_movement(g,cid);
        }
        for (int i = 0; i < RB_STAGE_SIZE; i++) rb_bag_free(&snap_under[i]);
    }
    g->position_change_occurred_this_turn=1;
    g->formation_change_occurred_this_turn=1;
    rb_recalc_constants(g);
    rb_trigger_auto_abilities_for_movement_current(g);
    if(g->activating_card>=0)
        rule_log_activated(g,g->activating_card,"[[log_rotation]]");
    return 1;
}

/* ─────────────────────── h_choice (execute_choice) ──────────────────────────────
   Rust misc.rs:3724-3777 execute_choice. Its choice_card_no / conditional_choice
   / choice_player_id writes live at choice.rs:130-154, INSIDE
   store_pending_choice — which the C reaches as rb_queue_pause_for_choice.
   choice.rs:142-153 is the seat rule, and it must be reproduced HERE because
   pause_for_choice has no `choice_maker` and cannot derive it:

       if choice_maker == Some("opponent") {
           let opponent_id = if entry.player_id == "p1" { "p2" } else { "p1" };
           entry.choice_player_id = Some(opponent_id);
       } else {
           entry.choice_player_id = Some(entry.player_id.clone());
       }

   Two details are load-bearing:

   - It measures against the ENTRY's player_id (the ability MASTER), not
     g->active and not against the computed `who`. On a `target="both"` split the
     entry's player_id is still the master while `who` has already been resolved,
     so the two disagree and using `who` stamps the wrong seat.

   - The write is UNCONDITIONAL, so it cannot be left to pause_for_choice's
     `choice_player_id.is_empty()` default: that default runs only when nothing
     stamped the seat, and here something always does. Stamping before the pause
     also matches Rust, where store_pending_choice sets the field and THEN calls
     pause_for_choice, whose queue.rs:329 `is_some()` guard sees it and skips the
     universal default.
    Rule 9.6.2.2: a card or ability that requires a choice has it made while the
    card is played / the ability resolves -- this handler owns that prompt. */
int h_choice(GameState *g, int actor, const AbilityEffect *e){
    /* If already resolving (resume path), skip re-emit */
    if(rb_resolver_active(g)) return 1;

    /* Rust's execute_effect always runs attached to a queue entry
       (queue.rs:311-409), so pause_for_choice always has one to stamp. The C
       can reach h_choice with n_entries == 0 (measured d: Emma's debut played
       from hand), leaving choice_player_id unstamped and the choice hosted by
       no entry. Mint only when nothing is pending (a pending answer belongs to
       the existing entry and cur must not move). */
    if(!g->queue.has_pending &&
       (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries))
        rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");

    const char *choice_maker = rbe_choice_maker_str(e);
    /* The choice maker is relative to the ABILITY's owner (the entry's
       player_id), not to the active seat: Emma's debut is played by p1 on a p1
       turn and still asks the OPPONENT of p1. */
    int base_seat = g->active;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[g->queue.cur].player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            base_seat = pid[1] - '1';
    }
    int who = base_seat;
    if(rb_target_player_is(choice_maker, RB_TARGET_OPPONENT)) who = base_seat^1;

    if(g->queue.has_pending) return 1;

    /* choice.rs:84-101 -- a per-unit choice with ZERO qualifying cards is a
       multiplier of 0: no prompt is raised at all. */
    if (e->n_options > 0 && (e->per_unit || rbe_per_unit_bool(e))) {
        if (rb_rules_per_card_choice_qualifying(g, actor, e) <= 0) return 1;
    }

    int cnt   = e->count>=0 ? e->count : 1;
    int allow = e->is_optional ? 1 : 0;
    /* P2 step 9: options live on the current resolver (RbResolverAwaiting);
       clear any previous list and reprompt flag before rebuilding. */
    rb_resolver_choice_options_clear(g);
    /* Options are stored in PRINTED order, exactly as Rust does:
       misc.rs:3738-3743 builds `ConditionalChoice::Effects(opts.to_vec())`
       from the decoded `options` slice in wire order, and choice.rs:2606-2612
       resolves the answer with `all_options[idx]` — the SAME index the player
       picked. This used to walk the array backwards
       (`source_index = n_options - 1 - i`), so option 0 reached the player as
       the LAST printed option and every multi-option `choice` ability resolved
       the wrong branch. */
    rb_resolver_choice_options_build(g, e);

    /* Propagate parent choice's group_names to each child option (unless options
       define their own groups). */
    const char *group_names = rbe_group_names_str(e);
    const char *alternative_count_type = rbe_alternative_count_type_str(e);
    /* choice.rs:102-144 -- the parent's group_names is a SELECTION filter only
       when it is not a condition threshold (no alternative_count_type, no
       alternative_condition), no option carries its own groups, and the text
       is not the につき per-card shape. Kanon PL!SP-pb2-001-R's followup
       hand->stage move lost 『Liella!』 without this and prompted over every
       member in hand instead of taking the revealed one. */
    int options_have_own_groups = 0;
    for (int i = 0; i < e->n_options; i++)
        if (e->options[i] && rbe_group_names_str(e->options[i]))
            { options_have_own_groups = 1; break; }
    int propagate_group = group_names && *group_names &&
        !alternative_count_type && !e->alternative_condition &&
        !options_have_own_groups &&
        !((e->per_unit > 0) || rbe_per_unit_bool(e));
    if (propagate_group) {
        int n_opts = rb_resolver_choice_options_count(g);
        for (int i = 0; i < n_opts; i++) {
            AbilityEffect *opt = rb_resolver_choice_option_mut(g, i);
            if (!opt || rbe_group_names_str(opt)) continue;
            rbe_group_names_set(opt, group_names);
        }
    }
    rb_resolver_set_choice_reprompt_pending(g,
        e->alternative_condition &&
        alternative_count_type && !strcmp(alternative_count_type,"any_number") &&
        rb_eval_condition_for_host(g, actor, rb_resolver_resume_host(g), e->alternative_condition));
    char choice_debug[128];
    snprintf(choice_debug, sizeof(choice_debug),
             "[CHOICE_C] options=%d any_number=%d pending_options=%d",
             e->n_options, rb_resolver_choice_reprompt_pending(g),
             rb_resolver_choice_options_count(g));
    rb_log_push_verdict(choice_debug, "debug", 1);
    RB_DEBUG_LOG( "%s\n", choice_debug);

    rb_emit_choice(g, who, RB_CHOICE_SELECT_TARGET, NULL, NULL, cnt, allow, "choice");
    if(group_names && *group_names)
        rb_choice_set_str(&g->queue.pending.filter_group, group_names);
    /* choice.rs:143-153 — the seat, written BEFORE the pause so it is the
       `is_some()` value queue.rs:329 tests and the universal default skips it.
       Measured from the entry's player_id (the ability master), per
       choice.rs:144-149. A prompt with no current entry has no master to measure
       from and, exactly like Rust's current_entry_mut() returning None, stays
       unstamped. */
    {
        int cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            RbQueueEntry *ent = &g->queue.entries[cur];
            const char *master = ent->player_id[0] ? ent->player_id
                                                   : (actor == 0 ? "p1" : "p2");
            const char *seat = rb_target_player_is(choice_maker, RB_TARGET_OPPONENT)
                             ? ((master[0] == 'p' && master[1] == '1') ? "p2" : "p1")
                             : master;
            snprintf(ent->choice_player_id, sizeof(ent->choice_player_id), "%s", seat);
        }
    }
    rb_queue_pause_for_choice(g, &g->queue.pending);
    /* choice.rs:231-239 — 「『X』のカード1枚につき、以下から1つを選ぶ」
       (PL!-pb2-016-P＋/R) stores the number of FURTHER offerings on the queue
       entry before the first prompt resolves, so the per-card choice repeats
       once per qualifying card (「同じ選択肢を2回以上選んでもよい」). */
    {
        rb_rules_set_choice_repeats(g, rb_rules_per_card_choice_repeats(g, actor, e));
    }
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_CONDITIONAL_CHOICE);
    
    return 1;
}


/* ─────────────────────── rb_position_change_with_destination ────────────────── */
/* Rule 11.11.1: position change moves a member to a different area; 11.11.2:
   an occupied destination swaps. Rule 4.5.5.3: under-cards move with the
   member, which is why stage_swap carries under_cards. */
int rb_position_change_with_destination(GameState *g, int actor,
                                         const AbilityEffect *e,
                                         const char *destination, int host_cid){
    if(!destination || rb_core_zone_is(destination, RB_CORE_ZONE_SAME_AREA)) return 1;
    int tgt = actor;
    if(e->target && rb_target_player_is(e->target, RB_TARGET_OPPONENT)) tgt=actor;
    else if(rb_target_player_is(e->target, RB_TARGET_BOTH))  tgt=actor;
    RbPlayer *P=&g->p[tgt];

    /* exclude_position check */
    const char *exclude_pos = rbe_exclude_position_str(e);
    if(exclude_pos && !strcmp(destination,exclude_pos)) return 0;

    /* front resolution — position.rs:969-984.
     * Rust reads `gs.activating_card` and looks it up on
     * `resolve_target_player("self")` — the SELF seat, NOT the effect's target
     * and not the host. The C read `host_cid` on `g->p[actor]`, so a
     * target="opponent" position_change with destination "front" mirrored the
     * wrong stage's area. `.front_area()` is the mirror index
     * (RB_STAGE_SIZE-1-idx), which is what the C already computed; only the
     * SOURCE of the index changes. `unwrap_or("left")` is Rust's :981 default
     * for an activating card that is not on the self stage, and it is kept.
     *
     * Rule 4.5.7 / 4.5.7.1: areas face the opponent's mirrored area (left
     * faces right, center faces center, right faces left), so "front" is the
     * mirror index computed below. */
    char front_buf[16];
    const char *dest_use = destination;
    if(rb_core_zone_is(destination, RB_CORE_ZONE_FRONT)){
        int src_front=-1;
        int act = (g->activating_card >= 0) ? g->activating_card : host_cid;
        int self_pl = misc_target_player(actor, e);
        if(act>=0)
            for(int q=0;q<RB_STAGE_SIZE;q++)
                if(g->p[self_pl].stage[q]==act){src_front=q;break;}
        int front_idx = src_front>=0 ? (RB_STAGE_SIZE-1-src_front) : 0;
        const char *names[3]={"left","center","right"};
        dest_use = names[front_idx];
        strncpy(front_buf,dest_use,sizeof front_buf-1);
    }
    int dst=rb_stage_position_index(dest_use);
    if(dst<0||dst>=RB_STAGE_SIZE) return 0;

    const char *source_pos = rbe_source_position_str(e)
                          ? rbe_source_position_str(e)
                          : rbe_position_str(e);
    if(source_pos && *source_pos){
        int src=rb_stage_position_index(source_pos);
        if(src<0||src>=RB_STAGE_SIZE) return 0;
        if(P->stage[src]==RB_EMPTY_SLOT) return 1;
        if(src==dst) return 1;
        int a=P->stage[src], b=P->stage[dst];
        stage_swap(g,tgt,src,dst);
        g->position_change_occurred_this_turn=1;
        /* position.rs:1052-1058: record_stage_position_swap then
           trigger_auto_abilities_for_movement_current. stage_swap only fills
           recently_moved, so every area-move watcher (which reads the
           PositionChangeEvents / turn_area_movements that the record builds)
           stayed silent on this arm. */
        rb_record_stage_position_swap(g, a, src, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return 1;
    }
    const char *target_member = rbe_target_member_str(e);
    if(target_member && strcmp(target_member,"this_member")!=0){
        /* card_no branch */
        int cur=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++){
            int cid=P->stage[i];
            if(cid==RB_EMPTY_SLOT) continue;
            Card c;
            if(!rb_decode_card_by_index((uint32_t)cid,&c)) continue;
            int match = c.card_no_idx && rb_card_string(c.card_no_idx)
                     && !strcmp(rb_card_string(c.card_no_idx),target_member);
            rb_free_card(&c);
            if(match){cur=i;break;}
        }
        if(cur<0) return 1;
        if(cur==dst) return 1;
        int a=P->stage[cur], b=P->stage[dst];
        stage_swap(g,tgt,cur,dst);
        g->position_change_occurred_this_turn=1;
        /* position.rs:1091-1097 -- same record + movement scan as the arm above. */
        rb_record_stage_position_swap(g, a, cur, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return 1;
    }
    /* this_member branch — position.rs:1074-1117.
     *
     * Rust reads `self.session.activating_card_id`, which is the RESOLVER's
     * activating card (`AbilityResolver::new(..., activating_card_id)`,
     * ability/resolver.rs:146/:389) and is fed from `gs.activating_card` at the
     * dispatch seam — NOT the host the ability is attached to. The C read
     * `host_cid`, i.e. the host. Those differ on every path where the two are
     * not the same card: a live card's ability moving "this member" (the
     * activating live card is not on stage at all), a constant ability
     * re-pointed at its own host, and any gained ability. In those cases the
     * C looked for the HOST on stage, found the wrong slot or none, and either
     * moved the wrong member or returned 0 and dropped the destination.
     *
     * `g->activating_card` is preferred, with `host_cid` as the fallback for
     * the shapes where Rust has no activating card either (Rust then returns
     * `Err` at :1114-1116, which the C's `return 0` already mirrors).
     *
     * Rust's `Err` when the activating card is not on stage (:1108-1113) is
     * reproduced by the `return 0` below, so the destination is dropped either
     * way rather than applied to an arbitrary area. */
    int src=-1;
    {
        int act = (g->activating_card >= 0) ? g->activating_card : host_cid;
        if(act>=0)
            for(int q=0;q<RB_STAGE_SIZE;q++) if(P->stage[q]==act){src=q;break;}
    }
    if(src<0) return 0;
    if(src==dst) return 1;
    int a=P->stage[src], b=P->stage[dst];
    stage_swap(g,tgt,src,dst);
    g->position_change_occurred_this_turn=1;
    /* position.rs:1132-1137 records the swap; :1148-1150 triggers the
       movement scan and recalculates. */
    rb_record_stage_position_swap(g, a, src, b, dst);
    rb_recalc_constants(g);
    rb_trigger_auto_abilities_for_movement_current(g);
    return 1;
}
