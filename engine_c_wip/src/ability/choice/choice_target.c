#include "rabuka_internal.h"
/* choice/choice_target.c — SelectTarget handler and draw-any-number handler,
   split out of choice.c (Rust choice/target.rs). */

#include "choice_internal.h"

void rb_resolver_handle_select_target(RbAbilityResolver *self, GameState *g,
                                      const char *target, const char *selected) {
    if (!self || !g) return;
    const char *tgt = target ? target : (g->queue.pending.target && g->queue.pending.target[0] ? g->queue.pending.target : "");
    const char *sel = selected ? selected : "";
    RbChoiceTargetKind tck = choice_target_kind(tgt);
    int answerer = (self->actor == 0 || self->actor == 1) ? self->actor
                                                           : choice_pending_seat(g, g->active);
    if (g->queue.pending.route == RB_ROUTE_CONDITIONAL_CHOICE) {
        int idx = atoi(sel);
        int n_opts = rb_resolver_choice_options_count(g);
        int reprompt = rb_resolver_choice_reprompt_pending(g);
        char choice_debug[128];
        snprintf(choice_debug, sizeof(choice_debug),
                 "[CHOICE_RESULT] selected=%s available=%d reprompt=%d",
                 sel, n_opts, reprompt);
        rb_log_push_verdict(choice_debug, "debug", 1);
        RB_DEBUG_LOG( "%s\n", choice_debug);
        if (idx < 0 || idx >= n_opts) {
            clear_choice_options(g);
            rb_resolver_clear_choice_state(self);
            return;
        }
        /* choice/target.rs:91-106 — 「『X』のカード1枚につき、以下から1つを選ぶ」
           (PL!-pb2-016-P＋/R) owes one further offering per qualifying card.
           On those repeats Rust restores the FULL option list (「同じ選択肢を
           2回以上選んでもよい」), so the picked option is NOT removed here. */
                int per_card_repeat = rb_rules_consume_choice_repeat(g);
        AbilityEffect *selected = rb_resolver_choice_option_mut(g, idx);
        if (!per_card_repeat) rb_resolver_choice_options_remove(g, idx);
        self->conditional_choice = idx;
        self->has_pending_choice = 0;
        rb_clear_pending_choice(g);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            g->queue.entries[g->queue.cur].effect_started = 1;
        if (!reprompt && !per_card_repeat) {
            /* Detach the remaining options; `selected` was already removed. */
            rb_resolver_choice_options_clear(g);
        }
        if (!selected) return;
        /* The branch belongs to the ABILITY, so 「自分」/「相手」 are relative to
           the ability's owner -- the entry's player_id -- not to whoever
           happens to be active. Keying off g->active made Emma's debut
           (played by p1, choice_maker=opponent) grant its opponent-target
           blades to p1: [GAIN_WHO] actor=1 target=opponent who=0. */
        int base_seat = g->active;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[g->queue.cur].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                base_seat = pid[1] - '1';
        }
        /* The executor seat is the ABILITY OWNER. The branch's own `target`
           field is then resolved INSIDE the effect (self/opponent relative to
           that owner). The old code pre-flipped the seat on the branch target
           and the effect flipped it again: Emma's opponent-target branch ran
           as p2 and granted to p1. */
        int actor = base_seat;
        (void)selected->target;
        int host = rb_resolver_resume_host(g);
        rb_resolver_move_reset(g);
        rb_resolver_set_resume_eff(g, NULL);
        /* Run the branch through the normal effect executor, INCLUDING a
           discard/waitroom move_cards branch. The old shortcut hand-built a
           bare SelectCard (zone, card_type, count) and dropped the branch's
           own group_names / cost_limit / heart_colors AND its candidate list,
           so the answer mapped to the raw waitroom index and every member
           passed the filter. The move executor raises the same prompt with the
           full filter and filtered_indices, and it is Rust's path.
           MEASURED 2026-12-21: parity_target_player 25 -> 21 once the
           SelectPosition answer kept its resume_host (engine.c /
           src/ability/choice/ guards). */
        /* resolver.rs:1317 publishes `gs.activating_card = activating_card`
           for the WHOLE resolution. The C answer frame restores it on entry, so
           a branch effect that runs here would otherwise execute with a stale
           value (measured: 鬼塚冬毬's wait bullet recorded cause card 0, and
           真姫 ab#1's own-effect gate then rejected the wait it should accept).
           Scope the publish to the branch execution, same rule as
           pos_swap_with_cause below. */
        int saved_act_branch = g->activating_card;
        if (host >= 0) g->activating_card = host;
        rb_execute_effect_ex(g, actor, selected, host);
        g->activating_card = saved_act_branch;
        if (rb_has_pending_choice(g)) {
            /* The selected branch opened a sub-choice (e.g. 手札を1枚控え室に
               置く): when that answer resolves, the epilogue must re-offer the
               full per-card option list for the next qualifying card. */
            if (per_card_repeat) rb_resolver_set_choice_reprompt_pending(g, 1);
            if (rb_effect_dest_str(selected))
                rb_resolver_set_move_destination(g, rb_effect_dest_str(selected));
            { if (rbe_state_change_has(selected)) rb_resolver_set_move_state(g, rbe_state_change_str(selected)); }
            /* Only when the prompt's own producer has not parked one: the
               executed option may have raised a prompt that already set its
               host (h6: the SelectPosition producer set 3008, this line
               rewrote it to the choice's -1). */
            if (rb_resolver_resume_host(g) < 0)
                rb_resolver_set_resume_host(g, host);
        }
        /* On a per-card repeat the FULL option list (including `selected`)
           stays live for the next offering, so `selected` must NOT be freed
           here; it is freed once the final offering removes it above. */
        if (!per_card_repeat) {
            if (rb_has_pending_choice(g)) {
                /* Executing `selected` raised a sub-choice that parked a
                   non-owning view (target_selection_eff / resume_eff) onto
                   this same tree. Transfer ownership to the arena so the
                   answer path can still read it and the match destructor
                   frees it once; freeing it here was a use-after-free whose
                   symptom depended on heap reuse (corrupted resource strings
                   on the follow-up gain_resource). */
                if (!rb_effect_arena_own(g, selected))
                    rb_effect_free(selected);
            } else {
                rb_effect_free(selected);
            }
        }
        if (!rb_has_pending_choice(g) && per_card_repeat) {
            /* choice/target.rs:95-106 — re-offer the FULL option list for the
               next qualifying card, once the selected branch has resolved. */
            if (rb_resolver_choice_options_count(g) > 0) {
                emit_choice_reprompt(g);
            } else {
                clear_choice_options(g);
            }
            return;
        }
        if (!rb_has_pending_choice(g) && reprompt) {
            if (rb_resolver_choice_options_count(g) > 0) {
                emit_choice_reprompt(g);
            } else {
                clear_choice_options(g);
            }
        }
        return;
    }
    /* target-based routing via typed enum (SelectTargetKind) */
    if (tck == RB_CTK_CHOICE || tck == RB_CTK_CHOICE_STRING) {
        self->has_pending_choice = 0; rb_clear_pending_choice(g); return;
    }
    if (!strcmp(tgt, "pay_optional_cost:skip_optional_cost") || strstr(tgt, "pay_optional") || strstr(tgt, "skip_optional")) {
        /* Rust: `SelectTargetKind::PayOptionalCostSkipOptionalCost =>
           self.handle_optional_cost_payment(gs, selected)` (choice.rs:2813-2815),
           and handle_optional_cost_payment (cost/handlers.rs:1393) is the faithful
           port: it clears `last_cost_waited_members`, pays the gate's energy via
           `cost.energy_count_any()` against `cost.target`, runs the "unless you
           pay" alternative on skip, and stamps cost_paid /
           optional_cost_result / effect_started itself.

           This arm used to re-do a two-line subset of that inline and left the
           rest uncalled, which is the "correctly ported but never called" defect
           class:

             - the energy debit was gated on `gs->queue.deferred`, but the drain
               deliberately never parks `deferred` (ability_queue.c:1258-1260), so
               the guard was always false and answering "pay" debited NOTHING;
             - the amount came from `entries[cur].cost`, a C-only carrier Rust
               has no equivalent of, which had zero writers tree-wide until the
               energy gate started stamping it — and even stamped, it only ever
               names an energy gate, so it is not the general charge;
             - on skip, `alternative_effect` ("unless you pay") never ran, and
               `effect_started` was left as-is instead of being reset.

           Rust re-derives the charge from `gs.entry_cost()` at ANSWER time; that
           is rb_entry_cost() here, so the entry keeps its own cost and the C-only
           carrier is no longer consulted. */
        int pay = (atoi(sel)!=0 || !strcmp(sel,"1") || !strcmp(sel,"yes"));
        const AbilityEffect *entry_cost = rb_entry_cost(g);
        rb_resolver_clear_choice_state(self);
        rb_handle_optional_cost_payment(g, answerer, entry_cost, pay);
        return;
    }
    /* W2 sibling -- the SAME guard as the answer dispatcher in
       src/ability/choice/choice_resume.c, in the other dispatcher.
       Leaving it would have kept the branch dead on the `tgt` path while
       "fixing" it on the `pending.target` path. `strstr(tgt,
       "pay_cost_all_discard")` cannot match: Rust's literal is
       "pay_cost_all:discard_all" (enums.rs:705) and that is what every producer
       in this tree spells. Routed through the exact-match table, like the arms
       above it ("choice", the pay/skip target, "double_baton_touch") which all
       use strcmp. */
    if (rb_select_target_kind_from_str(tgt) == RB_STK_PAY_COST_ALL_DISCARD) {
        rb_handle_pay_cost_all_discard(g, answerer, sel);
        rb_resolver_clear_choice_state(self);
        rb_drain_ability_queue(g);
        return;
    }
    if (!strcmp(tgt, "double_baton_touch")) {
        rb_resolver_handle_double_baton_touch(g, sel);
        return;
    }
    if (!strcmp(tgt, "primary_alternative")) {
        rb_resolver_handle_primary_alternative(self, g, sel);
        return;
    }
    if (tck == RB_CTK_POSITION_DESTINATION || tck == RB_CTK_POSITION_DESTINATION_ALIAS) {
        /* choice.rs:2819-2826 — `Some(ChoiceRoute::Raw(s)) if
           s.starts_with("position_change") => return self
           .handle_position_change_choice(gs, choice_card_no, selected)`. The
           route is the ENTRY's `choice_card_no`, and it is the ONLY thing that
           tells handle_position_change_choice WHICH seat and WHICH source
           position the answer applies to (choice.rs:3119-3155 splits it back
           into target / explicit_source_pos).

           This arm used to pass the LITERAL "position_change:self", which
           discards both halves: the tail misc.c already stamped on the entry
           (`position_change:{target}:{tail}`, position.rs:151/273/427) and the
           real target. `explicit_source_pos` therefore stayed NULL and the
           answer fell to the fallback at the bottom of
           rb_resolver_handle_position_change_choice, which needs the ACTIVATING
           member — but `resume_eff` is NULL on this path and `s_activating_card`
           has already been cleared, so NOTHING moved and the swap was silently
           dropped.

           The entry's route string is read from the pair the header reserves for
           it (`has_choice_route_raw` / `choice_route_raw`, ability_queue.c:466).
           The fallback keeps the old literal for a prompt raised with no current
           entry, which is the only way that stamp can be absent. */
        char route_buf[80];
        const char *route = "position_change:self";
        /* The prompt belongs to the entry that raised it (choice_entry, set at
           pause -- queue.rs's "the prompt belongs to THIS entry"), and `cur` can
           have advanced past it while the prompt is still open (measured: the
           formation prompt owns entry 0 while the watchers it enqueued make
           cur=1). Read the owner first. */
        int cur = g->queue.choice_entry;
        if (cur < 0 || cur >= g->queue.n_entries) cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            const RbQueueEntry *en = &g->queue.entries[cur];
            if (en->has_choice_route_raw && en->choice_route_raw[0]) {
                snprintf(route_buf, sizeof(route_buf), "%s", en->choice_route_raw);
                route = route_buf;
            }
        }
        rb_resolver_handle_position_change_choice(self, g, route, sel);
        return;
    }
    /* apply_replacement (choice/target.rs:288-326 handle_apply_replacement).
       The prompt offers the pair [Apply replacement, Don't apply]; the C
       answer arrives as the option INDEX, so index 0 is Apply (Rust reads the
       first option's card_id "1"). On accept the alternate body runs and the
       original event is SUPPRESSED (replacement_original_suppressed); on
       decline the original effect executes. */
    if (rb_select_target_kind_from_str(tgt) == RB_STK_APPLY_REPLACEMENT) {
        int accepted = (atoi(sel) == 0);
        rb_resolver_clear_choice_state(self);
        rb_rules_apply_pending_replacement(g, accepted, answerer);
        return;
    }
    /* area_select (result_handlers.rs:89-113). This arm was ABSENT here — the
       only copy of it lived in rb_resolver_provide_choice_result, which has no
       callers, so on the live path the answer fell through to the
       "record chosen target then clear" default below and the picked area was
       thrown away. */
    if (!strcmp(tgt, "area_select")) {
        choice_store_area_select(self, g, sel);
        rb_resolver_clear_choice_state(self);
        rb_resolver_resume_pending_actions(self);
        return;
    }
    if (!strcmp(tgt, "heart_color") || !strcmp(tgt, "heart_colour")) {
        rb_resolver_handle_heart_color_selection(self, g, sel);
        return;
    }
    if (!strcmp(tgt, "choice_condition")) {
        rb_resolver_handle_choice_condition(self, g, sel);
        return;
    }
    if (tck == RB_CTK_CONDITIONAL_OPTIONAL) {
        rb_resolver_handle_conditional_optional(g, sel);
        return;
    }
    if (!strcmp(tgt, "draw_any_number") || !strcmp(tgt, "draw:draw_any_number")) {
        rb_resolver_handle_draw_any_number(g, sel);
        return;
    }
    if (tck == RB_CTK_ORDER) {
        rb_resolver_handle_order_selection(g, sel);
        return;
    }
    if (tck == RB_CTK_SELF_OR_OPPONENT || tck == RB_CTK_SELF_OR_OPPONENT_CAMEL) {
        const char *chosen = "self";
        RbChoiceTargetKind ack = choice_target_kind(sel);
        if (ack == RB_CTK_OPPONENT || !strcmp(sel, "相手")) chosen="opponent";
        else if (ack == RB_CTK_SELF || !strcmp(sel, "自分")) chosen="self";
        /* The resume path hands this arm the raw option INDEX as selstr
           (rb_resume_with_choice_indices_impl in
           src/ability/choice/choice_resume.c snprintf "%d"), never the option
           string, so the
           two string arms above were unreachable from rb_resume_with_choice
           and every answer collapsed to "self". Rust's SelectTarget carries
           options [自分, 相手] by default (selection.rs:211-234) and all 6
           corpus choose_target_player nodes carry exactly that order, so
           index 1 is opponent. */
        else if (!strcmp(sel, "1")) chosen = "opponent";
        else if (!strcmp(sel, "0")) chosen = "self";
        self->spawn_target = (choice_target_kind(chosen) == RB_CTK_OPPONENT)?1:0;
        self->spawn_target_set = 1;
        if (rb_resolver_resume_eff(g)) rb_set_chosen_target(rb_resolver_resume_eff(g), chosen);
        /* push inner effect as pending (Rust effect_steps[0]) */
        if (rb_resolver_resume_eff(g) && rb_resolver_resume_eff(g)->n_child>0) {
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                rb_queue_set_pending_actions(g, 1);
                /* NOT rb_resolver_resume_pending_actions: that wrapper takes and
                   FREES the batch without executing it
                   (rb_resolver_resume_pending_actions in
                   src/ability/choice/choice_resume.c -- the entry path has
                   already run batches parked by ITSELF). This
                   batch is different: it is the freshly parked effect_steps
                   clone, which no entry path has executed, so discarding it
                   loses the step outright (PL!N-bp3-010-P never recycled).
                   Execute via the queue path, which pops each clone as it runs
                   it, so nothing remains for a later drain to double-run. */
                rb_queue_resume_pending_actions(g);
            } else {
                /* INLINE activation: no queue entry exists, so
                   rb_queue_set_pending_actions/resume have nothing to own the
                   batch and the step is lost (parity_target_player a: after
                   the self_or_opponent gate the live never left the waitroom
                   and no draw happened). Run the parked child directly.
                   `resume_eff` is the choose_target_player node; child[0] is
                   the sequential Rust names effect_steps[0]. */
                int seat = (self->actor == 0 || self->actor == 1) ? self->actor : answerer;
                if (seat < 0) seat = 0;
                rb_execute_effect_ex(g, seat, rb_resolver_resume_eff(g)->child[0],
                                     rb_resolver_resume_host(g));
            }
            return;
        }
        rb_resolver_clear_choice_state(self);
        return;
    }
    if (strstr(tgt, "position_change")) {
        rb_resolver_handle_position_change_choice(self, g, tgt, sel);
        return;
    }
    if (tck == RB_CTK_OR_CARD_TYPES) {
        /* look.rs::handle_or_card_types -- the answer was recorded by the
           caller in src/ability/choice/choice_resume.c; re-enter the parent
           look_and_select's
           select half with it. The generic default below only clears, so the
           select never ran again and the chosen type was dropped. */
        int who = answerer;
        rb_resolver_clear_choice_state(self);
        rb_look_resume_or_gate(g, who);
        return;
    }
    /* default: record chosen target then clear */
    if (rb_resolver_resume_eff(g) && sel[0]) rb_set_chosen_target(rb_resolver_resume_eff(g), sel);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(g);
}

