#include "rabuka_internal.h"
/* choice/choice_reveal.c — reveal / revealed / success-zone / entry-cost-reveal /
   looked-at / stage selection handlers, split out of choice.c along Rust's
   choice.rs handler groups. */

#include "choice_internal.h"

/* cost.c:2653 — shared sequential-cost epilogue (choice/mod.rs:189). */
extern int rb_finish_sequential_cost(GameState *g);

/* ── effect_uses_selected_cards (cost.c:150, mirroring util.rs) ────────────
   cost.c keeps a file-static copy; this one is needed because Rust's
   handle_reveal_selection filters its `selected_effect` on the same predicate
   (choice.rs:1624-1628) to decide whether the revealed ids become the
   resolver's selected_cards. */
int choice_effect_uses_selected_cards(const AbilityEffect *e)
{
    if (!e) return 0;
    if (rb_effect_source_str(e) && !strcmp(rb_effect_source_str(e), "selected_cards")) return 1;
    for (int i = 0; i < e->n_child; i++)
        if (choice_effect_uses_selected_cards(e->child[i])) return 1;
    return 0;
}

/* The effect that consumes the answer, mirroring Rust's
   AbilityResolver::answering_effect(gs) across the C's three carriers: the
   parked resume_eff, the current entry's decoded effect, else the owned clone
   parked in the entry's pending_actions (inline / dummy-entry paths, e.g. a
   wrapper [cost, effect] or sequential tail). */
const AbilityEffect *choice_answering_effect(GameState *g)
{
    if (!g) return NULL;
    RbResolverState *r = rb_cur_resolver(g);
    if (r && r->in_flight.answering_eff) return r->in_flight.answering_eff;
    const AbilityEffect *eff = rb_resolver_resume_eff(g);
    if (eff) return eff;
    eff = rb_entry_effect(g);
    if (eff) return eff;
    int pe = (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
                 ? g->queue.choice_entry : g->queue.cur;
    if (pe < 0 || pe >= g->queue.n_entries) return NULL;
    const RbQueueEntry *en = &g->queue.entries[pe];
    const AbilityEffect *first = NULL;
    for (int k = 0; k < en->pending_actions_n; k++) {
        const AbilityEffect *pa = en->pending_actions[k];
        if (!pa) continue;
        if (!first) first = pa;
        if (choice_effect_uses_selected_cards(pa)) return pa;
    }
    return first;
}

/* ── choice_reveal_target_label (choice.rs:1515-1518 + 1563) ────────────────
   Rust carries ctx.target_player_id — the EFFECT's own target string, e.g.
   "opponent" for 相手の手札を…公開 — through handle_reveal_selection and
   re-publishes it on the re-prompt.  look.c publishes the RESOLVED seat
   ("p2") instead, so the label is re-derived from it: the C prompt keeps
   naming the seat it addresses, in the vocabulary the rest of the prompt
   layer uses. */
static void choice_reveal_target_label(const GameState *g, const char *tpid, int actor,
                                       char *out, int outsz)
{
    const char *t = (tpid && *tpid) ? tpid : "self";
    RbChoiceTargetKind tck = choice_target_kind(t);
    if (tck == RB_CTK_SELF || tck == RB_CTK_OPPONENT) {
        snprintf(out, outsz, "%s", t);
        return;
    }
    int who = rb_resolve_target_player(g, t);
    if (who < 0) { snprintf(out, outsz, "%s", t); return; }
    snprintf(out, outsz, "%s", (who == actor) ? "self" : "opponent");
}

/* ── handle_reveal_selection (choice.rs:1505-1684) ─────────────────────────
   Faithful port.  The C resolver is a per-answer stack object (Rust's
   AbilityResolver is a long-lived field), so the accumulation Rust keeps in
   `self.selected_cards` travels between answers in the re-prompt's
   filtered_indices — which is exactly the field Rust writes it into at
   choice.rs:1566-1571 and reads back at 1578-1582.  Hand POSITIONS (not card
   ids) are kept, because that is what Rust accumulates and what
   `resolve_indices_to_ids` consumes. */
/* Rust's AbilityResolver::selection.cards carries the accumulated hand
   positions across the any-number reveal re-prompt chain, kept SEPARATE from
   Choice.filtered_indices (which holds the remaining offered positions). The
   C resolver is stack-allocated per answer, so the accumulator lives here
   (the same pattern as s_pos_plan for formation changes). Reset from
   rb_queue_clear via rb_reveal_picked_clear so a new game/choice never inherits
   stale picks. */
/* R3e: reveal-pick accumulator lives in RbResolverState.selection.reveal_picked. */

void rb_resolver_handle_reveal_selection(RbAbilityResolver *self, GameState *g,
                                         const RbSelectionContext *ctx, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    RbResolverState *rres = rb_cur_resolver(g);
#ifdef RB_PROFILE_TIGHT
    (void)ctx;
#else
    RbSelectionContext local;
    if (!ctx) { memset(&local, 0, sizeof(local)); ctx = &local; }
#endif
    int actor = choice_pending_seat(g, g->active);
    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;
    int raw = selected ? atoi(selected) : -1;      /* ctx.indices[0], unmapped */
    const int *ans = self->n_answer_indices > 0 ? self->answer_indices : NULL;
    int n_ans = self->n_answer_indices;
    int count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    int blind = g->queue.pending.blind;
    char tpid[24];
    choice_reveal_target_label(g, g->queue.pending.target_player_id, actor,
                               tpid, sizeof(tpid));
    int who = rb_resolve_target_player(g, tpid);
    if (who < 0) who = actor;

    /* self.selected_cards carried from the previous answers (choice.rs:1566) */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, acc_heap, RB_MAX_ZONE);
    if (!acc_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define acc acc_heap
#else
    int acc[RB_MAX_ZONE];
#endif
    int n_acc = 0;
    memset(acc, 0, RB_MAX_ZONE * sizeof(int));
    /* select_card.rs:740-744 -- all_indices starts from the resolver's
       accumulated picks (selection.cards), NOT from the prompt's
       filtered_indices. For the any-number re-prompt, filtered_indices holds
       the REMAINING offered positions, so seeding acc from it made the second
       answer treat every unpicked card as already revealed (chisato cost
       Q129: expected PF 2,3,4 after the second pick, got PF 0). */
    if (rres) {
        for (int i = 0; i < rres->selection.reveal_picked.n && n_acc < RB_MAX_ZONE; i++)
            acc[n_acc++] = rres->selection.reveal_picked.v[i];
    }

    /* hand_positions = this answer's hand positions (choice.rs:1520-1531):
       count==0 (any_number) maps the display index through the prompt's
       filtered_indices, count>0 uses the answer's raw positions. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, hand_pos_heap, RB_MAX_ZONE);
    if (!hand_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define hand_pos hand_pos_heap
#else
    int hand_pos[RB_MAX_ZONE];
#endif
    int n_hand = 0;
    memset(hand_pos, 0, RB_MAX_ZONE * sizeof(int));
    if (count == 0 && g->queue.pending.n_filtered_indices > 0) {
        if (ans) {
            /* Every index of the answer, each mapped through the prompt's
               filtered list -- Rust reads the whole ctx.indices here. */
            for (int i = 0; i < n_ans; i++) {
                int a = ans[i];
                if (a >= 0 && a < g->queue.pending.n_filtered_indices && n_hand < RB_MAX_ZONE)
                    hand_pos[n_hand++] = g->queue.pending.filtered_indices[a];
            }
        } else if (raw >= 0 && raw < g->queue.pending.n_filtered_indices) {
            hand_pos[n_hand++] = g->queue.pending.filtered_indices[raw];
        }
    } else if (ans) {
        for (int i = 0; i < n_ans; i++)
            if (ans[i] >= 0 && n_hand < RB_MAX_ZONE) hand_pos[n_hand++] = ans[i];
    } else if (raw >= 0) {
        hand_pos[n_hand++] = raw;
    }

    /* choice.rs:1533-1576 — the answer is short of `count`, so accumulate and
       re-prompt for the remainder.  This is the 3 -> 2 -> 1 re-prompt.
       Rule 9.6.3.1: the specified number is owed until it is reached, so the
       short answer cannot be finalized. */
    if (n_hand > 0 && count > 0 && n_hand < count) {
        for (int i = 0; i < n_hand; i++) {
            int dup = 0;
            for (int j = 0; j < n_acc; j++) if (acc[j] == hand_pos[i]) { dup = 1; break; }
            if (!dup && n_acc < RB_MAX_ZONE) acc[n_acc++] = hand_pos[i];
        }
        int remaining = count - n_hand;
        /* select_card.rs:696-704 -- the short-answer arm appends the picked
           positions to `selection.cards` before the remainder prompt. */
        if (rres) {
            rb_i16vec_assign_int(&rres->selection.reveal_picked, acc, n_acc);
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
        if (!ch_heap) return;
#define ch (*ch_heap)
#else
        RbChoice ch;
#endif
        memset(&ch, 0, sizeof(ch));
        ch.kind = RB_CHOICE_SELECT_CARD;
        ch.count = remaining;
        ch.allow_skip = 0;
        ch.blind = blind;
        ch.is_reveal = 1;
        ch.route = RB_ROUTE_SELECT_CARDS;
        ch.actor = actor;
        strncpy(ch.zone, "hand", sizeof(ch.zone) - 1);
        strncpy(ch.target_player_id, tpid, sizeof(ch.target_player_id) - 1);
        if (g->queue.pending.card_type[0])
            strncpy(ch.card_type, g->queue.pending.card_type, sizeof(ch.card_type) - 1);
        /* Rule 4.1.2.3 / 4.11.2 (the hand instance): Rust's audit note at
           select_card.rs:494 says `blind` is prompt text only, and the C is the
           same -- it labels the prompt and does not hide a matching card from
           the engine. The hidden-information allowance itself is 9.6.3.1.4,
           noted at the empty-reveal exit below. */
        snprintf(ch.description, sizeof(ch.description),
                 "Select %d more card(s) from hand%s", remaining, blind ? " (blind)" : "");
        /* Rust select_card.rs rebuilds the re-prompt with `.filtered_indices` unset:
           the accumulated picks live in `selection.cards` (the C resolver's
           reveal_picked vec) and the timer positions the player names next are
           RAW hand positions, not the earlier picks. Writing the accumulator
           into filtered_indices emitted a spurious PF line and made the offered
           set collapse onto already-picked cards (umi PR-014 5-card hand). */
        g->queue.pending = ch;
        g->queue.has_pending = 1;
        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
        return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
    }

    /* choice.rs:1578-1598 — all_indices = the accumulated picks followed by
       this answer's, then resolve them against the TARGET player's hand. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, all_pos_heap, RB_MAX_ZONE);
    if (!all_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define all_pos all_pos_heap
#else
    int all_pos[RB_MAX_ZONE];
#endif
    int n_all = 0;
    memset(all_pos, 0, RB_MAX_ZONE * sizeof(int));
    for (int i = 0; i < n_acc; i++) all_pos[n_all++] = acc[i];
    for (int i = 0; i < n_hand; i++) {
        int dup = 0;
        for (int j = 0; j < n_all; j++) if (all_pos[j] == hand_pos[i]) { dup = 1; break; }
        if (!dup && n_all < RB_MAX_ZONE) all_pos[n_all++] = hand_pos[i];
    }
    int hand_n = g->p[who].hand.n;
    const int *to_reveal = (count == 0) ? hand_pos : all_pos;
    int n_to_reveal = (count == 0) ? n_hand : n_all;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, revealed_heap, RB_MAX_ZONE);
    if (!revealed_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define revealed revealed_heap
#else
    int revealed[RB_MAX_ZONE];
#endif
    int n_revealed = 0;
    memset(revealed, 0, RB_MAX_ZONE * sizeof(int));
    for (int i = 0; i < n_to_reveal; i++) {
        int pos = to_reveal[i];
        if (pos < 0 || pos >= hand_n) continue;
        int cid = g->p[who].hand.cards[pos];
        if (n_revealed < RB_MAX_ZONE) revealed[n_revealed++] = cid;
    }
    /* select_card.rs:763-773 — push_revealed_card(Ability) for every revealed
       id, attributed to the target player (target_player_index(target,
       ability_master_id)); the raw target string rides the prompt. */
    {
        const char *raw_target = g->queue.pending.target_player_id[0]
                                     ? g->queue.pending.target_player_id
                                     : "self";
        int owner = rb_resolve_target_player(g, raw_target);
        if (owner < 0 || owner > 1) owner = -1;
        for (int i = 0; i < n_revealed; i++)
            rb_revealed_push_owner(g, revealed[i], RB_REVEAL_ABILITY, owner);
        /* select_card.rs:800-812 — a reveal that is still paying the COST also
           records the revealed_cost_cards ledger (RevealType::Cost). The
           ledger gates remove_from_source_hands and selected_cards moves. */
        if (!effect_started) {
            for (int i = 0; i < n_revealed; i++)
                if (g->n_revealed_cost_cards < RB_MAX_ZONE)
                    g->revealed_cost_cards[g->n_revealed_cost_cards++] = revealed[i];
        }
    }
    /* choice.rs:1605-1612 — an empty skippable reveal closes the cost.
       Rule 9.6.3.1.4 / 4.11.2: a choice needing card information over the
       hidden hand is never guaranteed a matching card -- the player may treat
       it as absent -- so an empty reveal is a legal outcome; `allow_skip` is
       the prompt's own permission to close here. */
    if (n_revealed == 0 && allow_skip && !effect_started) {
        if (cur >= 0 && cur < g->queue.n_entries) {
            g->queue.entries[cur].cost_paid = 1;
            g->queue.entries[cur].optional_cost_result = 0;
        }
        if (rres) rb_i16vec_clear(&rres->selection.reveal_picked);
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    /* choice.rs:1617-1622 logs [[log_reveal_hand:n=N]]; the C port has no rule
       log sink for it, exactly as the looked_at reveal above. */
    /* choice.rs:1624-1628 + 1636-1638 — the revealed ids become the resolver's
       selected_cards only when the effect actually reads that zone. */
    const AbilityEffect *selected_effect = choice_answering_effect(g);
    int selected_uses = choice_effect_uses_selected_cards(selected_effect);
    RB_DEBUG_LOG( "[REVEAL_PUB] eff=%p action=%s src=%s uses=%d n_revealed=%d\n",
            (void *)selected_effect,
            (selected_effect && rb_effect_action_str(selected_effect)) ? rb_effect_action_str(selected_effect) : "-",
            (selected_effect && rb_effect_source_str(selected_effect)) ? rb_effect_source_str(selected_effect) : "-",
            selected_uses, n_revealed);
    if (selected_uses) {
        self->n_selected_cards = 0;
        for (int i = 0; i < n_revealed; i++)
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = revealed[i];
    }

    /* choice.rs:1640-1671 — the any_number arm keeps prompting while hand
       positions remain.  The re-prompt's filtered_indices are the REMAINING
       positions (not the accumulated ones), so the count==0 mapping above
       resolves the display index to a hand position. */
    if (count == 0 && allow_skip && !effect_started && n_all > 0) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, remaining_pos_heap, RB_MAX_ZONE);
        if (!remaining_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define remaining_pos remaining_pos_heap
#else
        int remaining_pos[RB_MAX_ZONE];
#endif
        int n_remaining = 0;
        memset(remaining_pos, 0, RB_MAX_ZONE * sizeof(int));
        for (int i = 0; i < hand_n; i++) {
            int taken = 0;
            for (int j = 0; j < n_all; j++) if (all_pos[j] == i) { taken = 1; break; }
            if (!taken && n_remaining < RB_MAX_ZONE) remaining_pos[n_remaining++] = i;
        }
        if (n_remaining > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch, 0, sizeof(ch));
            ch.kind = RB_CHOICE_SELECT_CARD;
            ch.count = 0;
            ch.allow_skip = 1;
            ch.is_reveal = 1;
            ch.route = RB_ROUTE_SELECT_CARDS;
            ch.actor = actor;
            strncpy(ch.zone, "hand", sizeof(ch.zone) - 1);
            strncpy(ch.target_player_id, tpid, sizeof(ch.target_player_id) - 1);
            if (g->queue.pending.card_type[0])
                strncpy(ch.card_type, g->queue.pending.card_type, sizeof(ch.card_type) - 1);
            strncpy(ch.description, "Select more cards to reveal from hand (or skip to finish)",
                    sizeof(ch.description) - 1);
            for (int i = 0; i < n_remaining; i++) ch.filtered_indices[i] = remaining_pos[i];
            ch.n_filtered_indices = n_remaining;
            /* select_card.rs:817-821 -- `selection.cards` becomes all_pos
               (the accumulated picks) while `filtered_indices` carries the
               REMAINING offered positions. Persist that split for the next
               answer so the picks are not confused with the offers. */
            if (rres) {
                rb_i16vec_assign_int(&rres->selection.reveal_picked, all_pos, n_all);
            }
            g->queue.pending = ch;
            g->queue.has_pending = 1;
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    }
    /* select_card.rs:851-858 — shared cost epilogue: a sequential cost may
       yield MID-cost here (reveal leg 1 of 2); pay the outstanding sub-costs
       before resuming the effect. A resumed sub-cost that pauses on its own
       prompt stops here and lets the outer resume store that choice. */
    /* The answered prompt is still stamped on g->queue (the answer wrapper
       restores it so this handler can read zone/target); it is NOT a live
       choice. Drop the flag before paying the sequential tail so the test
       below sees only a prompt a resumed sub-cost actually raised. */
    g->queue.has_pending = 0;
    rb_finish_sequential_cost(g);
    if (rb_has_pending_choice(g)) {
        publish_selected_cards(self);
        if (rres) rb_i16vec_clear(&rres->selection.reveal_picked);
        return;
    }
    /* select_card.rs:864-873 — when the answering effect reads selected_cards
       and the entry has not started yet, start it and re-queue that effect so
       the parked resolver executes it (C's pending-actions twin of Rust's
       set_pending_actions(vec![effect.clone()])). Cloned while the decoded
       effect pointer is still live. */
    int requeue_effect = (!effect_started && selected_uses && selected_effect);
    if (requeue_effect) {
        AbilityEffect *store_eff = (AbilityEffect *)selected_effect;
        rb_queue_store_pending_actions(g, &store_eff, 1);
    }
    /* select_card.rs:859-863 — settle deferred binaries by explicit pay
       verdict (reveal confirmed), then clear the answered choice state. */
    rb_pay_deferred_costs(g, choice_master_seat(g, g->active), NULL);
    publish_selected_cards(self);
    rb_resolver_clear_choice_state(self);
    if (rres) rb_i16vec_clear(&rres->selection.reveal_picked);
    if (requeue_effect && cur >= 0 && cur < g->queue.n_entries)
        g->queue.entries[cur].effect_started = 1;
    /* choice.rs:1674-1683 — resume_pending_actions. */
    rb_resolver_resume_pending_actions(self);
#ifdef RB_PROFILE_TIGHT
#undef remaining_pos
#undef acc
#undef hand_pos
#undef all_pos
#undef revealed
#endif
}

/* Physical-source removal for revealed_cards picks lives in util.c
   (rb_remove_card_from_physical_zones), the single port of Rust
   transport.rs:186-265 remove_one_from_physical_zones. */

/* ── handle_revealed_cards_selection (choice.rs:1542) — faithful: move from revealed_cards to dst, select_action accumulation, discard_remaining ── */
void rb_resolver_handle_revealed_cards_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    /* select_card.rs:884 `ctx.mfi(&ctx.indices)` -- EVERY picked index is
       mapped through the pending choice's filtered list. This handler used to
       read only the FIRST index of a multi-card answer (`selected` is one
       number), so a "select up to N" reply moved exactly one card: the
       daisuki once-per-turn board discarded 1 of its 2 revealed cards and the
       re-yell consumed 3 deck cards instead of the pinned 5
       (blade_heart_two_or_fewer_discard_all_and_re_yell_test.rs:142-149). */
    int mapped[RB_MAX_ZONE];
    int n_mapped = 0;
    if (ctx && ctx->n > 0) {
        /* Already map_choice_index-mapped by the multi-index caller
           (choice_handle_multi_indices), which is the C spelling of Rust's
           ctx.mfi(&ctx.indices) at select_card.rs:884. */
        for (int i = 0; i < ctx->n && n_mapped < RB_MAX_ZONE; i++)
            if (ctx->indices[i] >= 0) mapped[n_mapped++] = ctx->indices[i];
    } else {
        int idx0 = selected ? atoi(selected) : -1;
        if (idx0 >= 0) idx0 = map_choice_index(&g->queue.pending, idx0);
        if (idx0 >= 0) mapped[n_mapped++] = idx0;
    }
    int idx = n_mapped > 0 ? mapped[0] : -1;
    /* The prompt offers the FILTERED list (rb_move_prompt_fill_filtered),
       while this handler indexes g->revealed_cards RAW -- map the answer
       through the pending choice's filtered indices first, exactly as the
       other answer arms do (choice.rs mapped_indices). */
    const char *dst = NULL;
    /* The destination chain: the parked effect's own destination first, then
       the mover's surviving resume slot, and only then the prompt's target --
       which is a PLAYER name ("self"), not a zone, so using it as a fallback
       sent cards to a bogus zone (measured: card 3006 placed with dst='self'
       landed in BOTH hand and waitroom). Rust reads the effect/entry
       destination, never the player field. */
    if (rb_resolver_resume_eff(g) && rb_effect_dest_str(rb_resolver_resume_eff(g))) dst = rb_effect_dest_str(rb_resolver_resume_eff(g));
    else if (rb_resolver_move_destination(g)[0]) dst = rb_resolver_move_destination(g);
    else if (g->queue.pending.target[0]) dst = g->queue.pending.target;
    if (!dst) dst = "waitroom";
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[REVEAL_SEL] idx=%d n_revealed=%d dst=%s select_action=%d\n",
                idx, g->n_revealed, dst, g->queue.pending.card_type[0] != '\0');
    /* select_card.rs:907-946 -- discard the remaining revealed cards only
       when the EFFECT says discard_remaining (move/selection.rs:46 parks it
       on the Choice; the C reads it off the still-parked resume effect). The
       old code used "card_type present" as the proxy, so a filtered move
       whose card_type was empty discarded the non-matching cards the effect
       wanted to keep (Q251 mixed pool: the [Score] live left the pool). */
    int discard_remaining = rb_resolver_resume_eff(g)
                              ? (rbe_discard_remaining_int(rb_resolver_resume_eff(g)) != 0)
                              : 0;
    if (n_mapped > 0) {
        /* transport.rs:305-331 -- take the picks out of revealed_cards in
           DESCENDING index order, keeping each card's reveal kind (Yell vs
           Ability/Cost) beside it; then transport.rs:332-337 removes ALL
           picked cards from their physical zones BEFORE placing any
           (transport.rs:338-360). The old single-phase take+place let a
           second copy of the same id take the first copy back out of the
           waitroom, losing one card of a duplicate-id pick. */
        for (int k = 0; k < n_mapped; k++)
            for (int j = k + 1; j < n_mapped; j++)
                if (mapped[j] > mapped[k]) { int t = mapped[k]; mapped[k] = mapped[j]; mapped[j] = t; }
        int moved_ids[RB_MAX_ZONE];
        unsigned char moved_yell[RB_MAX_ZONE];
        int n_moved = 0;
        for (int k = 0; k < n_mapped; k++) {
            int pos = mapped[k];
            if (pos < 0 || pos >= g->n_revealed) continue;
            int cid = g->revealed_cards[pos];
            moved_yell[n_moved] = (unsigned char)rb_revealed_is_yell_at(g, pos);
            rb_revealed_remove_at(g, pos);
            moved_ids[n_moved++] = cid;
        }
        for (int k = 0; k < n_moved; k++)
            rb_remove_card_from_physical_zones(g, moved_ids[k], !moved_yell[k]);
        for (int k = 0; k < n_moved; k++) {
            int cid = moved_ids[k];
            rb_choice_send_to_dst(g, actor, cid, dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            /* select_card.rs:895-897 -- `self.selection.moved_cards.extend(moved)`.
               The C Selection relay is g->resolution_moved (read first by
               resolve_moved_cards_source, condition.c), so a following
               conditional_on_result 「1枚以上控え室に置かれた場合」 sees the cards
               this answer moved. Without it moved_n read 0 and DIA's re-yell
               followup never ran (parity_yell order_filler_deck_dia_first). */
            rb_resolver_moved_push(g, cid);
            /* select_card.rs:897 `self.selection.moved_cards.extend(moved)`:
               the C relay of selection.moved_cards is g->recently_moved. Without
               it selection_targets_still_valid (resource.rs:1731-1758) still
               considered the revealed pick a valid blade recipient and the
               following gain_resource handed the blade to the card in hand
               instead of the activating member (parity_cost_and_effect O2:
               maki's ブレード×3 went to the recovered card, got 0 on maki). */
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                g->recently_moved[g->n_recently_moved++] = cid;
        }
        if (discard_remaining) {
            /* if destination is discard_remaining, move rest */
            for (int i=g->n_revealed-1;i>=0;i--) {
                int rcid=g->revealed_cards[i];
                rb_choice_send_to_dst(g, actor, rcid, "waitroom");
            }
            rb_clear_revealed_cards(g);
        }
    } else if (idx < 0) {
        /* skip: if allow_skip and discard_remaining, clear revealed */
        if (g->queue.pending.allow_skip) rb_clear_revealed_cards(g);
    }
    /* select_card.rs:947-957 --
          // When user skips an optional revealed_cards selection, clear any
          // pending sequential actions (e.g. re_yell should not fire after skip).
          let is_opponent_action = ctx.target_player_id.as_deref() == Some("opponent");
          if ctx.indices.is_empty() && ctx.allow_skip && ctx.count > 0
              && !is_opponent_action && moved.is_empty()
          { gs.ability_queue.take_pending_actions(); }
       Without it the parked sequential tail [re_yell, perform_yell] ran after a
       DECLINED optional discard (parity_jidou_move_yell
       daisuki_skip_discard_no_re_yell: got 1 expected 0). */
    if (n_mapped == 0 && ctx && ctx->allow_skip && ctx->count > 0 &&
        choice_target_kind(ctx->target_player_id) != RB_CTK_OPPONENT) {
        rb_queue_take_pending_actions(g);
    }
    (void)ctx;
    /* The answer must resume the parked batch, not just drain the queue: the
       conditional_on_result that raised this reveal parked its `finish`
       continuation in entry.pending_actions (compound.c, Rust
       conditional_on.rs:39-45), and only rb_resolver_resume_pending_actions
       consumes it. With a plain drain the followup (Umi's draw-if-no-live) was
       dropped. */
    rb_resolver_clear_choice_state(self);
    rb_resolver_resume_pending_actions(self);
}

/* ── handle_success_live_zone_selection (choice.rs:1603) — faithful: move from success zone with validation ── */
void rb_resolver_handle_success_live_zone_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected) {
    (void)ctx;
    int pl = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, "success", ids, RB_MAX_ZONE);
    if (idx >= 0 && idx < n) {
        int cid = ids[idx];
        /* The producing effect's own destination first (Rust parks it ON the
           Choice, selection.rs:45); the C slot is resume_move_destination,
           which rb_move_prompt_carry_resume_context writes for every move
           prompt. resume_eff is already cleared when the answer arrives, so the
           old body silently fell back to the waitroom and a success-zone
           selection destined for the hand parked the card in the waitroom
           (parity_zone_source F). */
        const char *dst = NULL;
        if (rb_resolver_resume_eff(g) && rb_effect_dest_str(rb_resolver_resume_eff(g)))
            dst = rb_effect_dest_str(rb_resolver_resume_eff(g));
        else if (rb_resolver_move_destination(g)[0])
            dst = rb_resolver_move_destination(g);
        else
            dst = "waitroom";
        rb_move_card(g, pl, cid, "success", dst, -1);
        if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_entry_cost_reveal (choice.rs:1651) — faithful: reveal hand card for cost, handle filtered_indices, any_number ── */
void rb_resolver_handle_entry_cost_reveal(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int cur = g->queue.cur;
    int cost_count = g->queue.pending.count;
    int is_any = (cost_count==0 && g->queue.pending.allow_skip);
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, actor, "hand", ids, RB_MAX_ZONE);
    if (idx >=0 && idx < n) {
        int cid = ids[idx];
        rb_revealed_push(g, cid, RB_REVEAL_COST);
        if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
        /* cost reveal also counts toward cost tracking */
        if (cur>=0) g->queue.entries[cur].optional_cost_result=1;
        if (is_any && g->n_revealed < n) {
            /* any_number re-prompt for reveal */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
            ch.count=0; ch.allow_skip=1; strncpy(ch.target,"reveal",sizeof(ch.target)-1);
            ch.actor=actor;
            g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        if (!is_any && self->n_selected_cards < cost_count) {
            int rem = cost_count - self->n_selected_cards;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch2_heap);
            if (!ch2_heap) return;
#define ch (*ch2_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
            ch.count=rem; ch.allow_skip=0; strncpy(ch.target,"reveal",sizeof(ch.target)-1);
            ch.actor=actor;
            g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    } else if (idx < 0 && g->queue.pending.allow_skip) {
        if (cur>=0) g->queue.entries[cur].optional_cost_result=0;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_looked_at_selection (choice.rs:1749) — faithful: select from looked_at pool, handle is_select_action, any_number ── */
/* Q86 / Q122 (select_card.rs:1136-1149): once the taken cards leave the
   looked-at pool and the source deck is empty, the refresh happens at the
   next check timing (Rule 10.2.2.1); a pure look/rearrange on the deck does
   not refresh until cards actually leave the deck zone. */
void rb_resolver_handle_looked_at_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int is_select = (g->queue.pending.card_type[0] != '\0');
    int ids[RB_MAX_ZONE];
    int n = rb_looked_at_pool(g, actor, ids, RB_MAX_ZONE);
    if (idx >=0 && idx < n) {
        int cid = ids[idx];
        if (is_select) {
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            /* any_number handling for looked_at */
            int total = g->queue.pending.count;
            int is_any = (total==0 && g->queue.pending.allow_skip);
            if (is_any) {
                /* re-prompt if more cards remain */
                if ((int)self->n_selected_cards < n) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
                    if (!ch_heap) return;
#define ch (*ch_heap)
#else
                    RbChoice ch;
#endif
                    memset(&ch,0,sizeof(ch));
                    ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"looked_at",sizeof(ch.zone)-1);
                    ch.count=0; ch.allow_skip=1; ch.actor=actor;
                    g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
                }
            } else if (total > 0 && (int)self->n_selected_cards < total) {
                int rem = total - self->n_selected_cards;
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
                if (!ch_heap) return;
#define ch (*ch_heap)
#else
                RbChoice ch;
#endif
                memset(&ch,0,sizeof(ch));
                ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"looked_at",sizeof(ch.zone)-1);
                ch.count=rem; ch.allow_skip=0; ch.actor=actor;
                g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
            }
            /* move looked_at cards to revealed for later handling */
            for (int i=0;i<self->n_selected_cards;i++) rb_revealed_push(g, self->selected_cards[i], RB_REVEAL_ABILITY);
        } else {
            /* move directly to discard/energy etc. */
            const char *dst = g->queue.pending.target[0] ? g->queue.pending.target : "waitroom";
            rb_choice_send_to_dst(g, actor, cid, dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
        }
    } else if (idx < 0 && g->queue.pending.allow_skip) {
        /* skip for any_number: finalize */
        if (self->n_selected_cards>0) for(int i=0;i<self->n_selected_cards;i++) rb_revealed_push(g, self->selected_cards[i], RB_REVEAL_ABILITY);
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* Rust misc.rs:1408-1411: the target-selection prompt carries `filtered_indices` = the
   STAGE SLOT positions of the filter-matching candidates, so the player's answer indexes
   the candidate list (Rust choice.rs:2044 `ctx.mfi`) rather than the raw stage. The C
   producers of this choice (src/ability/effects/misc.c `try_create_target_selection_choice`,
   src/engine.c gain_resource fallback) leave the field empty, so derive it here from the
   choice's own declared card_type / group filter — the same filter the answer is validated
   against below. A choice that already carries filtered_indices is left untouched. */
void stage_build_filtered_slots(GameState *g, int pl) {
    RbChoice *ch = &g->queue.pending;
    if (ch->n_filtered_indices > 0) return;                 /* producer narrowed it */
    if (!ch->card_type[0] && !ch->filter_group[0]) return;  /* nothing declared to filter on */
    int n = 0;
    for (int slot = 0; slot < RB_STAGE_SIZE && n < RB_MAX_ZONE; slot++) {
        int cid = g->p[pl].stage[slot];
        if (cid == RB_EMPTY_SLOT || cid < 0) continue;
        if (ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) continue;
        if (ch->filter_group[0] && !choice_card_matches_group_csv(cid, ch->filter_group)) continue;
        ch->filtered_indices[n++] = slot;
    }
    if (n > 0) ch->n_filtered_indices = n;
}

/* Rust choice.rs:1006-1008 — `validate_card` is `choice.as_filter().matches`, i.e. the
   SelectCard choice's own card_type + group_names + characters. Applied per picked card
   exactly like the Rust handler does before pushing it onto the selection pool. The
   group is matched CSV-aware (choice_card_matches_group_csv) and the name list
   through rb_card_matches_characters, both of which Rust reaches via
   util::matching_indices (util.rs:1274) on the same filter. */
int stage_choice_accepts(const GameState *g, int cid) {
    const RbChoice *ch = &g->queue.pending;
    if (ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) return 0;
    if (ch->filter_group[0] && !choice_card_matches_group_csv(cid, ch->filter_group)) return 0;
    if (ch->n_characters > 0) {
        const char *names[16];
        for (int i = 0; i < ch->n_characters && i < 16; i++) names[i] = ch->characters[i];
        if (!rb_card_matches_characters(cid, names, ch->n_characters)) return 0;
    }
    return 1;
}

/* Publish a validated stage pick into the GameState-level selection pool. The C resume
   path builds a stack-local RbAbilityResolver (rb_resume_with_choice_indices_internal),
   so the resolver's own selected_cards dies with the frame; GameState.selected_cards is
   the pool the deferred target-selection effect reads back (choice.c:2574). */
int stage_publish_selected(GameState *g, int cid) {
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[SEL_PUB] cid=%d n_before=%d\n", cid, g->n_selected_cards);
    for (int i = 0; i < g->n_selected_cards; i++)
        if (g->selected_cards[i] == cid) return 0;
    if (g->n_selected_cards >= RB_MAX_RECENTLY_MOVED) return 0;
    g->selected_cards[g->n_selected_cards++] = cid;
    return 1;
}

/* Rust misc.rs:1412-1413 — the effect saved for the target-selection prompt has
   target_count CLEARED, so re-running it applies the resource to the cards the player
   picked (Rust misc.rs:1840-1841) instead of re-deriving targets from the stage.
   `extra_int` in misc.c treats an empty value as absent, so blanking the value is the
   faithful C equivalent of `saved.set_target_count(None)`. */
void stage_saved_effect_clear_target_count(AbilityEffect *e) {
    if (!e) return;
    if (rbe_target_count_has(e)) rbe_target_count_set(e, NULL);
}

/* Combined-pool target="both" activation budget (Rust carried flags). Called
   once after the change_state self-half prompt is answered. A pick spends the
   one activation budget so the deferred opponent half no-ops; a skip leaves it
   free and the generic decline gate (choice_resume.c) suppresses the self
   re-apply while keeping the parked opponent arm. */
void choice_both_activation_answer(GameState *g, int picked) {
    if (!g || !rb_resolver_both_activation_pending_self(g)) return;
    rb_resolver_set_both_activation_pending_self(g, 0);
    if (picked) rb_resolver_set_both_activation_spent(g, 1);
}

void rb_resolver_handle_stage_selection(RbAbilityResolver *self, GameState *g,
                                      const RbSelectionContext *ctx, const char *selected) {
    /* Faithful port of choice.rs:2011 handle_stage_selection, is_select_action branch.
       Rust maps the answer through SelectionContext::mfi (choice.rs:2044) — i.e.
       through the choice's filtered_indices, which the target-selection producer fills
       with STAGE SLOT positions (Rust misc.rs:1408-1411) — and then reads
       player.stage.stage[slot] by slot (choice.rs:2057-2058), validating each card
       against the choice filter (choice.rs:2060). The previous C body instead used the
       raw answer as an index into a COMPACTED stage-card list and only pre-filtered for
       one hard-coded pending.target string, so any choice carrying filtered_indices
       resolved to the wrong member and the pick never reached the effect that consumes
       it. For is_select_action we record the selection (no immediate zone move); the
       effect moves/consumes it later. Otherwise we move stage cards to dst. */
    if (!self || !g) return;
    /* C6 / choice.rs:2174 — `match self.awaiting.stage_select_intent.take()`.
     * Rust DISPATCHES on the prompt's declared intent before anything else, and
     * takes it, so the value is consumed by this answer alone. The C had no
     * reader at all (MEASURED 0: `bash tools/zz_refs.sh s_stage_select_intent`
     * found the declaration and two writers only), so the ChangeStateWait
     * producer in cost.c -- which is Rust's handlers.rs:965-966 -- reached
     * this function with nothing to say what the prompt WAS, and both of its
     * prompt sites leave `pending.target` EMPTY (cost.c:1623-1636 and
     * :2300-2322), so the only intent test available here, the
     * `!strcmp(ch->target, "change_state")` guess at choice.c:1938, could never
     * fire for them: the members the player picked to be put to WAIT were moved
     * to `dst` below instead.
     *
     * choice.rs:2175-2189, verbatim:
     *     Some(StageSelectIntent::ChangeStateWait) => {
     *         if !cards.is_empty() && entry.is_some_and(|e| !e.effect_started) {
     *             for &cid in &cards {
     *                 gs.mods.add_orientation_modifier(cid, "wait");
     *                 gs.last_cost_waited_members.push(cid);
     *             }
     *         }
     *         // Effect phase: the stored ChangeState pending-action re-applies.
     *     }
     * The effect_started guard is load-bearing: after the effect has started
     * Rust deliberately does NOT wait here, leaving it to the re-driven
     * ChangeState (this port's state.c "Honour prior selected_cards relay").
     *
     * Take it ONCE per call and consume it on BOTH the is_select and the plain
     * arm, since which of the two runs is a property of the ANSWER path and not
     * of the intent: Rust takes at :2174 before the `is_select_action` test. */
    int stage_intent = rb_cost_take_stage_select_intent(g);
    /* Rust stage_discard.rs:214-225 / :306-309: a combined target="both"
       activation self-half answer spends the single budget on a pick, or
       on a skip drops only the self re-apply so the deferred opponent half
       still runs. */
    int stage_picked = (selected && *selected) ? 1 : 0;
    choice_both_activation_answer(g, stage_picked);
    int pl = rb_resolve_target_player(g, g->queue.pending.target_player_id[0] ?
                                      g->queue.pending.target_player_id : "self");
    if (pl < 0 || pl > 1) pl = choice_master_seat(g, g->active);
    /* choice.rs:2011 `if ctx.is_select_action {` -- a property of the CHOICE,
       set by the emitter (.is_select_action(true)), never derived from the
       filter fields. The C's proxy was "the prompt carries a card_type", which
       is true of an ordinary MOVE prompt too (stage discard carries
       member_card), so the sacrifice in PL!S-bp3-006-R+'s effect recorded the
       pick and returned WITHOUT moving anyone (parity_cost_and_effect N1).
       A move prompt is recognisable by its own resume context: the producer
       rb_move_prompt_card_selection always writes queue.resume_move_destination
       (move.c:688-720), and no select prompt does. Intents and saved
       target-selection effects are the other select carriers.
       NOTE: the pending target cannot be used -- a move prompt copies the
       effect's target ("self"/"opponent") onto it too (move.c:1135-1137). */
    int from_move_prompt = rb_resolver_move_destination(g)[0] != '\0';
    /* A change_state target prompt is a SELECT, not a move, whatever a
       previous move prompt left in the sticky slot. state.c stamps
       target="change_state" on the choice it raises (state.c:592) and parks the
       effect for re-execution; the route field cannot separate the two because
       state.c sets RB_ROUTE_SELECT_CARDS as well. Without this, the pick was
       dropped as if it were a move and the deferred change_state re-ran with
       n_sel=0, re-prompting for ever (measured: rb_engine auto-match stalled at
       turn 6 with mv_dst='discard' left over from another card's move). */
    int is_change_state_select =
        choice_target_kind(g->queue.pending.target) == RB_CTK_CHANGE_STATE;
    /* `resume_move_destination` is a STICKY queue slot (move.c:743-747 says so
       outright): an answer that consumed it does not clear it, so the NEXT
       prompt inherits it. Measured on F_q106: kanon's discard-to-hand answer
       left 'hand' behind, and the second kanon's target-selection prompt was
       then read as a plain move prompt -- the pick was dropped and the parked
       invalidate effect re-ran with n_sel=0 for ever. The move producer also
       stamps RB_ROUTE_SELECT_CARDS on the choice it raises
       (move.c:1199), and a target-selection prompt carries route NONE
       (measured [RESUME_ANY] route=0), so the route is the per-choice half of
       the test that the sticky slot cannot provide. Rust needs neither: the
       flag is a field of the Choice itself (types.rs:122). */
    int is_plain_move_prompt = from_move_prompt && !stage_intent &&
                               rb_resolver_target_selection_eff(g) == NULL &&
                               g->queue.pending.route == RB_ROUTE_SELECT_CARDS &&
                               !is_change_state_select;
    int is_select = (g->queue.pending.card_type[0] != '\0') &&
                    !is_plain_move_prompt; /* proxy for is_select_action */
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[STAGE_ANS] intent=%d tse=%p mv_dst='%s' eff=%s ct='%s' is_select=%d target='%s'\n",
                stage_intent, (void *)rb_resolver_target_selection_eff(g),
                rb_resolver_move_destination(g),
                (rb_resolver_resume_eff(g) && rb_effect_action_str(rb_resolver_resume_eff(g)))
                    ? rb_effect_action_str(rb_resolver_resume_eff(g)) : "-",
                g->queue.pending.card_type, is_select, g->queue.pending.target);
    int idx = selected ? atoi(selected) : -1;
    if (stage_intent == 2) {
        /* stage_discard.rs:388-436 -- StageSelectIntent::PlaceEnergyDeckUnder.
           The producer (effects/misc.c h_place_energy_under_member, Rust
           energy.rs:442-466) parked the effect and asked WHICH member. Place
           `count` energy from the deck under that member, record the movement
           events (Rust :417-431) and finish. */
        const AbilityEffect *eff = rb_resolver_resume_eff(g)
                                       ? rb_resolver_resume_eff(g) : rb_entry_effect(g);
        if (eff && idx >= 0) {
            stage_build_filtered_slots(g, pl);
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int want = eff->count > 0 ? eff->count : 1;
                int placed[RB_MAX_ZONE]; int np = 0;
                for (int k = 0; k < want && np < RB_MAX_ZONE; k++) {
                    if (g->p[pl].energy_deck.n == 0) break;
                    /* Bag::draw is index 0 (core/zones.rs:1196-1206). */
                    int eid = g->p[pl].energy_deck.cards[0];
                    for (int j = 0; j < g->p[pl].energy_deck.n - 1; j++)
                        g->p[pl].energy_deck.cards[j] = g->p[pl].energy_deck.cards[j + 1];
                    g->p[pl].energy_deck.n--;
                    rb_stage_place_under_card(&g->p[pl], slot, eid);
                    placed[np++] = eid;
                }
                for (int k = 0; k < np; k++)
                    rb_record_card_movement(g, placed[k], RB_ZONEID_ENERGY_DECK,
                                            RB_ZONEID_UNDER_MEMBER, pl, 0);
                if (np > 0) {
                    for (int k = 0; k < np && self->n_moved_cards < RB_MAX_RECENTLY_MOVED; k++)
                        self->moved_cards[self->n_moved_cards++] = placed[k];
                    rb_recalc_constants(g);
                }
            }
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    if (stage_intent) {
        /* the ChangeStateWait card set, collected first so the wait is applied
         * to exactly the validated cards and not to the raw answer */
        int waited[RB_STAGE_SIZE];
        int n_waited = 0;
        if (idx >= 0) {
            stage_build_filtered_slots(g, pl);
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int cid = g->p[pl].stage[slot];
                if (cid != RB_EMPTY_SLOT && cid >= 0 && stage_choice_accepts(g, cid)) {
                    /* choice.rs:2160 — dedup against selection.cards. The C's
                     * single-answer path holds at most one card here, so this is
                     * the same test with a one-element vec. */
                    int dup = 0;
                    for (int k = 0; k < self->n_selected_cards; k++)
                        if (self->selected_cards[k] == cid) dup = 1;
                    if (!dup) waited[n_waited++] = cid;
                }
            }
        }
        int cur_i = g->queue.cur;
        int eff_started = (cur_i >= 0 && cur_i < g->queue.n_entries)
                          ? g->queue.entries[cur_i].effect_started : 0;
        if (n_waited > 0 && !eff_started) {
            for (int i = 0; i < n_waited; i++) {
                rb_set_orientation(g, waited[i], "wait");
                if (g->n_last_cost_waited_members < RB_STAGE_SIZE)
                    g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                        (int16_t)waited[i];
            }
        }
        /* choice.rs:2189 — "Effect phase: the stored ChangeState pending-action
         * re-applies with wait-immunity filtering", then the arm falls out of
         * the match and the enclosing function returns Ok(()) at :2319. The C's
         * spelling of "return Ok(())" is the same
         * clear_choice_state_and_resume every other arm below uses. No card is
         * moved to `dst`: on this intent the prompt IS the state change. */
        /* Inline activation remainder: the C inline debut path parks the
           ability's EFFECT in queue.deferred (engine.c:1027-1034) because it
           has no queue entry to re-drive; after the cost's target prompt is
           answered that effect is the remaining resolution and must run here. */
        if (!rb_has_pending_choice(g) && rb_resolver_deferred_eff(g)) {
            AbilityEffect *d = rb_resolver_deferred_eff(g);
            rb_resolver_set_deferred_eff(g, NULL);
            int host2 = rb_resolver_resume_host(g);
            /* Rust publishes `gs.activating_card` for the WHOLE resolution
               (resolver.rs:1317); the C restores it when the activation frame
               unwinds, so a deferred effect answering a cost prompt read the
               stale 0. The baton-touch arm's cost comparison reads it
               (condition.c:2816) and its guard is `act >= 0`, so 0 passed as a
               REAL card id: PL!HS-bp2-009-P compared the replaced member's cost
               against card 0 and the gate failed. Restore the host for the run
               and put it back afterwards -- the same rule as the continuation
               walk (choice.c:6485-6492). */
            int saved_act = g->activating_card;
            if (host2 >= 0) g->activating_card = host2;
            int dat = rb_effect_action_type(d);
            if (rb_effect_action_str(d) && (dat == RB_ACTION_PAY_ENERGY ||
                              dat == RB_ACTION_ACTIVATION_COST))
                rb_pay_cost(g, pl, d);
            else
                rb_execute_effect_ex(g, pl, d, host2);
            g->activating_card = saved_act;
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    if (is_select) {
        stage_build_filtered_slots(g, pl);
        if (idx < 0) {
            /* Rust choice.rs:2018-2020 / stage_discard.rs:213-254 — an empty answer
               takes the pending commands and clears the selection pool (skip of an
               optional target choice). Taking the parked batch is what stops the
               effect from being re-applied with an empty selection.
               Rule 9.6.3.1.3: a target that was not chosen is not selected, and
               the effects involving it are ignored. */
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[STAGE_SKIP] target='%s' deferred=%p pend_n=%d n_sel=%d\n",
                        g->queue.pending.target, (void *)rb_resolver_deferred_eff(g),
                        (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                            ? g->queue.entries[g->queue.cur].pending_actions_n : -1,
                        self->n_selected_cards);
            self->n_selected_cards = 0;
        } else {
            /* ctx.mfi(&ctx.indices): the answer indexes filtered_indices, which hold
               stage SLOT positions — read player.stage.stage[slot], not a compacted list. */
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int cid = g->p[pl].stage[slot];
                if (cid != RB_EMPTY_SLOT && cid >= 0 && stage_choice_accepts(g, cid)) {
                    RB_DEBUG_LOG( "[STAGE_TARGET_RESULT] pick=%d slot=%d cid=%d target=%s\n",
                            idx, slot, cid, g->queue.pending.target);
                    if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                        self->selected_cards[self->n_selected_cards++] = cid;
                    /* Publish to the GameState pool so the saved target-selection effect
                       re-executed by the resume consumes THIS pick. */
                    stage_publish_selected(g, cid);
                } else {
                    RB_DEBUG_LOG( "[STAGE_TARGET_RESULT] pick=%d slot=%d rejected\n", idx, slot);
                }
            }
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, "stage", ids, RB_MAX_ZONE);
    if (idx >= 0 && idx < n) {
        int cid = ids[idx];
        const char *dst = (rb_resolver_resume_eff(g) && rb_effect_dest_str(rb_resolver_resume_eff(g)))
                              ? rb_effect_dest_str(rb_resolver_resume_eff(g)) : "waitroom";
        rb_move_card(g, pl, cid, "stage", dst, idx);
        if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
        /* stage_discard.rs:503 -- gs.set_recently_moved_batch(valid_ids,
           Some("stage")). The following step's cost_reference:
           previous_moved_card prices against THIS batch, so without it the
           hand cost card from the previous cost step was the "previous moved"
           and 4+2=6 rejected the real cost-11 summon
           (parity_cost_and_effect N1). */
        g->n_recently_moved = 0;
        g->recently_moved[g->n_recently_moved++] = cid;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}
