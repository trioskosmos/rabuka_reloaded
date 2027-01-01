/* choice/choice_discard.c — discard selection helpers/handler and selection
   epilogue, split out of choice.c (Rust choice/stage_discard.rs). */

#include "choice_internal.h"

/* Caller-owned scratch buffers for discard selection. `cleanup` releases them
   on EVERY exit path (including early returns); rb_malloc/rb_free stay paired
   for the engine's heap meter. RbI16Vec grows geometrically, so no zone is
   silently truncated at the retired RB_MAX_ZONE (128) ceiling. */
static void choice_discard_free_int(void *addr)
{
    int **p = (int **)addr;
    if (*p) rb_free(*p);
    *p = NULL;
}
static void choice_discard_free_i16vec(void *addr)
{
    rb_i16vec_free((RbI16Vec *)addr);
}

/* Snapshot the seat's WHOLE waitroom into a caller-owned int array.
   `*out_buf` receives an rb_malloc'd buffer of g->p[seat].discard.n ints; the
   caller owns it and releases it via cleanup(choice_discard_free_int). The
   buffer is a borrowed view for the duration of the caller's scope — no helper
   retains the pointer. Returns the card count, or -1 on allocation failure. */
static int choice_discard_waitroom_ids(const GameState *g, int seat, int **out_buf)
{
    int cap = g->p[seat].discard.n;
    int *ids = (int *)rb_malloc((size_t)(cap > 0 ? cap : 1) * sizeof(int));
    if (!ids) return -1;
    *out_buf = ids;
    return rb_zone_cards(g, seat, "waitroom", ids, cap);
}

/* ── handle_discard_selection helpers ───────────────────────────────────
 *
 * choice.rs:2326-2613 (handle_discard_selection) threads FOUR things through
 * every arm of this function that the C collapsed onto `g->queue.actor` and a
 * hand-rolled remove-then-place pair:
 *
 *   1. `ctx.target_player_id.as_deref().unwrap_or("self")` — the SEAT the
 *      effect names, resolved with `gs.resolve_target_player` (G6). Every
 *      waitroom read (:2340, :2355, :2433, :2477, :2529, :2584) and every
 *      write (execute_selected_cards_from_zone's own `&target` argument,
 *      :2471, :2605) goes through it. The C used the seat that ANSWERED, so a
 *      target="opponent" prompt read the answering player's discard and wrote
 *      the answering player's stage. Compounded with the placement failure
 *      below, that made an opponent-labelled prompt DELETE the answering
 *      player's card.
 *   2. `self.awaiting.choice.destination` / `ctx.destination` — the effect's
 *      own destination (selection.rs:45). `queue.resume_move_destination` is
 *      the C spelling of it; `rb_move_prompt_carry_resume_context` (move.c:493)
 *      writes it from the same effect, unconditionally.
 *   3. `self.finalize_card_movement(..., state_change, ...)`
 *      (move/mod.rs:2490-2572) — the post-move side effects. Skipping it is why
 *      `queue.resume_move_state` had two writers and no reader, so an appeared
 *      member was never in wait and its own 登場 never fired.
 *   4. `execute_selected_cards_from_zone`'s filter pass — the answer is
 *      re-validated against the PROMPT's card_type / cost_limit / cost_total /
 *      group / characters, not accepted blindly.
 */

/* The SEAT a discard/waitroom SelectCard names. `target_player_id` is the
 * Choice field Rust's `prompt_card_selection` fills from
 * `effect.action_by` (selection.rs:39-43) and `rb_resolver_handle_select_target`'s
 * emitter mirrors into `target`; `target` alone is the fallback for producers
 * that only stamp the seat there. "self" is the MASTER seat
 * (game_state_abilities.c:827 `rb_resolve_master_id` = g->active), NOT seat 0 —
 * `rb_resolve_target_player` hard-codes "self" to 0 and is therefore wrong for
 * the second leg of a target="both" effect resolved on P2's turn. */

/* Mirror util::target_player_index (engine/src/ability/util.rs, reached from
 * choice.rs:1413 / :1490 / :2137 as `gs.resolve_target_player(target)`), whose
 * rule is engine/src/core/game_state/abilities.rs:2962-2981:
 *
 *     ("self",     master_p2) => player2 | ("self",     _) => player1
 *     ("opponent", master_p2) => player1 | ("opponent", _) => player2
 *     ("p1" | "player1")      => player1   ("p2" | "player2") => player2
 *
 * TWO divergences from that rule were here.
 *
 * 1. "p2"/"player2" were folded into the OPPONENT arm and XOR'd off the
 *    master. They are LITERAL seat names in Rust, so "p2" is always seat 1
 *    whatever the master is. That is what sent the deferred half of
 *    「自分と相手はそれぞれ、自身の控え室から…�� to the wrong seat.
 * 2. The master was `g->active`, the TURN player. It is
 *    `ability_master_id()` — the CURRENT QUEUE ENTRY's player_id
 *    (abilities.rs:2900-2904), with `owner_of_card(activating_card)` as the
 *    fallback (abilities.rs:2911-2914). rb_resolve_master_id (below) is that
 *    pair; it was g->active.
 */
static int choice_effect_target_seat(const GameState *g, int answering_seat)
{
    const char *t = NULL;
    if (g) {
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0])
            t = g->queue.pending.target_player_id;
        else if (g->queue.pending.target && g->queue.pending.target[0])
            t = g->queue.pending.target;
    }
    int master = g ? rb_resolve_master_id(g) : 0;
    if (master < 0 || master > 1)
        master = (answering_seat >= 0 && answering_seat <= 1) ? answering_seat : 0;
    if (!t || !t[0]) return master;
    /* abilities.rs:2964-2968 — only "self" and "opponent" are relative; every
     * other spelling, including "both" and anything unrecognised, is resolved
     * as Rust's match does, which returns player1 for the relative pair and
     * player1 for the rest. */
    RbChoiceTargetKind tck = choice_target_kind(t);
    if (tck == RB_CTK_OPPONENT) return master ^ 1;
    if (tck == RB_CTK_SELF)     return master;
    int pl = rb_resolve_target_player(g, t);
    return (pl >= 0 && pl <= 1) ? pl : master;
}

/* `Choice.destination` (selection.rs:45). `queue.resume_move_destination` is
 * the C slot for it and the move-side producer writes it from the very same
 * effect, so it is always this prompt's own destination.
 *
 * The old code preferred `rb_resolver_resume_eff(g)->destination` over it. That
 * pointer is the producing AbilityEffect (move.c:539 `resume_eff = e`) and on
 * the inline 登場 path the effect tree is a `Ability ab` LOCAL of
 * `rb_play_member` (engine.c:1159-1190) that has already returned by the time
 * the answer arrives — a use-after-return read on every discard answer. When no
 * destination is named, Rust falls back to the DISCARD (effects/move/mod.rs:2810-2830,
 * as documented in move.c:486-492); the C fell back to `pending.target`, which
 * holds the SEAT ("self"/"opponent"), i.e. it asked for a zone literally named
 * "self", which `zone_bag` cannot resolve — the third way this path could lose a
 * card. */
static const char *choice_effect_destination(const GameState *g)
{
    if (rb_resolver_move_destination(g)[0]) return rb_resolver_move_destination(g);
    return "discard";
}

/* `state_change` (Rust's `finalize_card_movement` third-from-last argument).
 * `queue.resume_move_state` is the queue's own copy of it and is what the
 * emitters stamp (the conditional-choice emitter reads the
 * effect's `state_change` extra into it); it had TWO writers and NO reader,
 * which is why no appeared member was ever in wait. When the writer that
 * produced this particular prompt did not run, fall back to the effect the
 * queue parked — the same read the old destination lookup performed — and
 * MEMOISE it into resume_move_state so a re-prompt keeps it. */
static const char *choice_effect_state_change(GameState *g)
{
    if (rb_resolver_move_state(g)[0]) return rb_resolver_move_state(g);
    const char *sc = NULL;
    if (rb_resolver_resume_eff(g)) sc = rbe_state_change_str(rb_resolver_resume_eff(g));
    if (sc && sc[0])
        rb_resolver_set_move_state(g, sc);
    return sc;
}

/* execute_selected_cards_from_zone's filter pass (effects/move/mod.rs:2656-2803 in
 * Rust; the C twin of the same pass is move.c:1852-1865). The picked card is
 * re-validated against the PROMPT's own filter rather than trusted, so an
 * answer that slips past the displayed candidate list cannot move a card the
 * ability is not allowed to touch. */
int choice_discard_pick_legal(const RbChoice *ch, int cid)
{
    if (ch->card_type && ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) return 0;
    /* Rust's `ctx.cost_limit` is an `Option<u8>` and the C's RbChoice cannot
     * represent None distinctly from Some(0): rb_emit_choice zeroes the struct
     * and the producer only writes the field when the ability carries the extra
     * (move.c:501-509), so "0 with no operator" is the ABSENT case. Read as a
     * limit it demands "cost <= 0" and rejects every card in the zone, which
     * turns a perfectly good answer into "no legal pick" and silently drops the
     * move — measured as 3 bp7 cases (wien x2, kanon_one_per_group) going from
     * ok to FAILED. */
    if (ch->cost_limit > 0 || (ch->cost_limit_op && ch->cost_limit_op[0])) {
        if (!rb_card_matches_cost_limit(cid, ch->cost_limit,
                                        (ch->cost_limit_op && ch->cost_limit_op[0]) ? ch->cost_limit_op : "<="))
            return 0;
    }
    /* cost_total is a BUDGET applied when building the candidate list and
       reprompts (Rust stage_discard.rs:520-554 filter_discard_by_budget), NOT
       a per-card re-validation on the answer. Rust's handle_discard_selection
       takes `_validate_card` and ignores it, and execute_selected_cards_from_zone
       builds a SelectionFilter (move/handlers.rs:407-421) with cost_limit but
       no cost_total. Re-checking a single card's cost against cost_total with
       only the operator's FIRST char ('<' from "<=") rejected a cost-4 card
       under "合計が4以下" (deploy_single_cost4_ok: [DISCARD_PICK_REJECTED]
       cid=3009 idx=1), so the deploy never happened. */
    if (ch->filter_group && ch->filter_group[0] && !rb_card_matches_group_str(cid, ch->filter_group)) return 0;
    if (ch->characters.n > 0) {
        const char *names[16];
        int nch = ch->characters.n < 16 ? ch->characters.n : 16;
        for (int i = 0; i < nch; i++) names[i] = ch->characters.v[i];
        if (!rb_card_matches_characters(cid, names, nch)) return 0;
    }
    return 1;
}

/* choice.rs:2594-2606 execute_selected_cards_from_zone, then effects/move/mod.rs:2494
 * finalize_card_movement. Returns 1 when the card reached its destination.
 *
 * THE CARD MUST NOT BE DESTROYED. Rust's `place_card_in_zone` returns true for
 * every destination (util.rs:2345-2399) and parks an unplaceable stage card in
 * the waitroom (util.rs:2363-2367), so a "not placed" outcome does not exist on
 * this path. The C lifted the card out of the waitroom first and then IGNORED
 * the verdict, so `empty_area` onto a full stage ended with the card in no zone
 * at all: board census 12 -> 11 and 14 -> 13 on the nico family. The rollback
 * below is the belt to util.c's braces; both are needed because the other two
 * rb_choice_send_to_dst destinations (under_member, an unresolvable zone name)
 * can still fail. */
/* move/handlers.rs:451-488 + move/mod.rs:259-356 — before moving a batch
   selected out of the waitroom, `execute_selected_cards_from_zone` calls
   `maybe_prompt_deck_order` with the owning effect's DeckOrderHint. When the
   effect carries placement_order=any_order and the batch has >1 card to a
   deck destination, Rust removes the cards from the source and parks a
   `SelectTarget { target: "order" }` prompt instead of placing them in
   selection order. C's rb_move_maybe_prompt_deck_order is the twin; build the
   effect view it reads from the discard-selection answer's own destination. */
/* DeckOrderHint::of(effect) in move/mod.rs:25-30 is read from the effect that
   OWNS THE PROMPT, not from whatever queue pointer happens to be live when the
   answer arrives. Rust's execute_selected_cards_from_zone (handlers.rs:451-488)
   asks maybe_prompt_deck_order with that hint; C's discard-selection answer has
   no effect tree (it may be freed by then, and cost prompts never reach
   rb_resume_with_choice_indices_impl), so the two prompt producers stamp this
   one-bit hint when the prompt is created: rb_emit_choice clears it and
   rb_choice_set_discard_order_any sets it. The `any_number` exclusion mirrors
   the is_select_action cost path (riko pb2-002), where Rust accumulates picks
   and writes them one at a time, so taken.len() never exceeds 1 and no order
   prompt is raised even though the cost carries placement_order=any_order. */
/* The bit lives on RbChoice itself (pending prompt state), not the resolver. */
void rb_choice_set_discard_order_any(GameState *g, int v) {
    if (g) g->queue.pending.discard_order_any = v ? 1 : 0;
}

static int choice_discard_maybe_prompt_deck_order(RbAbilityResolver *self,
                                                  GameState *g, int seat,
                                                  const int *picked, int n_picked,
                                                  const char *dst) {
    if (!g || !dst || n_picked <= 1 || !g->queue.pending.discard_order_any) return 0;
    AbilityEffect order_view;
    memset(&order_view, 0, sizeof(order_view));
    rb_effect_set_source_str(&order_view, "discard");
    rb_effect_set_dest_str(&order_view, dst);
    rbe_placement_order_set_borrowed(&order_view, "any_order");
    /* The C helper's relay-source removal only covers selected_cards /
       those_cards / recently_moved / preceding_moved, so "discard" leaves the
       cards in the waitroom until we remove them here (Rust :482). */
    if (!rb_move_maybe_prompt_deck_order(g, seat, &order_view, picked, n_picked))
        return 0;
    for (int i = 0; i < n_picked; i++) rb_waitroom_remove_card(&g->p[seat], picked[i]);
    if (self) self->sub_choice_created = 1;
    return 1;
}

static void choice_build_discard_reprompt(GameState *g, const RbChoice *ctx, int seat,
                                          int remaining, const char *en, int allow_skip,
                                          const RbI16Vec *fi);
static int choice_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int seat,
                                           int cost_total, const char *cost_total_op,
                                           RbI16Vec *out, int *out_remaining);
static int choice_filter_reprompt_by_matching(GameState *g, int seat,
                                              const RbI16Vec *matching_ids, int had_filter,
                                              RbI16Vec *out);

/* Rust's `self.awaiting.reprompt` (choice/stage_discard.rs:826): a deferred
   SelectCard reprompt parked behind an open sub-choice (here SelectPosition).
   C's resolver is stack-allocated per answer, so the deferred reprompt lives
   here and is reset from rb_queue_clear / test_game_new. */
/* R3e: deferred budget reprompt lives in RbResolverState.awaiting.discard_def_reprompt. */

static int choice_discard_move_card(RbAbilityResolver *self, GameState *g, int seat,
                                    int cid, const char *dst, const char *state_change,
                                    const char *target)
{
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_CHOICE_COPY(orig_p, &g->queue.pending);
    if (!orig_p) return 0;
#else
    RbChoice orig_local __attribute__((cleanup(rb_choice_cleanup))) = {0};
    rb_choice_copy(&orig_local, &g->queue.pending);
    RbChoice *orig_p = &orig_local;
#endif
    /* Rust: execute_selected_cards_from_zone dispatches a Stage / EmptyArea /
       SameArea destination through execute_stage_placement_choices
       (handlers.rs:554-565), which calls place_card_with_stage_choice -- so a
       multi-slot stage raises a SelectPosition and the card is placed by the
       ANSWER (placement.rs:417-478). The C shortcut rb_choice_send_to_dst ->
       rb_place_card_in_zone placed straight into the first empty slot and never
       asked (full_round2 N3/N8/N9). */
    int is_stage_dst = dst && (rb_core_zone_is(dst, RB_CORE_ZONE_STAGE) ||
                               rb_core_zone_is(dst, RB_CORE_ZONE_EMPTY_AREA) ||
                               rb_core_zone_is(dst, RB_CORE_ZONE_SAME_AREA));
    /* Rust does NOT exempt budgeted placements from SelectPosition: the
       remainder reprompt is parked in `self.awaiting.reprompt`
       (stage_discard.rs:770-828) and only surfaces AFTER the SelectPosition
       answer places the card. The old direct-placement shortcut lost
       SelectPosition entirely for 2枚まで (deploy_single_cost4_ok); the
       deferred reprompt slot above carries the remaining budget instead. */
    int budgeted = (orig_p->cost_total > 0 ||
                    (orig_p->cost_total_op && orig_p->cost_total_op[0]));
    /* move/handlers.rs:503-510 — a waitroom→stage selection against a FULL
       stage returns Ok(()) before touching the source zone: the card stays
       where it was (waitroom order unchanged) and no movement is recorded.
       The C removed the card first and, when the placement was refused,
       appended it to the END of the waitroom, reordering the zone and
       shifting every later prompt option list (deploy_stage_full_graceful:
       waitroom [A,B,C] became [B,C,A], PF 0,1 -> 0,2). */
    if (dst && rb_core_zone_is(dst, RB_CORE_ZONE_STAGE)) {
        int full = 1;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[seat].stage[i] < 0) { full = 0; break; }
        if (full) {
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[STAGE_FULL_SKIP] cid=%d seat=%d — stage full, card stays in place\n",
                        cid, seat);
            return 0;
        }
    }
    /* move/handlers.rs:614-631: a deck_top_or_bottom destination does NOT
       place the card -- it parks it in the taken state and raises the
       top-or-bottom choice, marking the resolver's sub-choice so the answer
       tail keeps the prompt. The generic send below fell into
       place_card_in_zone's catch-all (util.rs:2548-2555), which puts the card
       in HAND, and then finalize_choice cleared the never-answered prompt:
       measured F2/F6, deck 20 expected 21, the card in neither waitroom nor
       deck. */
    if (dst && rb_core_zone_is(dst, RB_CORE_ZONE_DECK_TOP_OR_BOTTOM)) {
        rb_move_prompt_deck_top_or_bottom(g, seat, cid, NULL, "discard", 0);
        rb_i16vec_assign_int(&g->queue.pending.filtered_indices, &cid, 1);
        if (self) self->sub_choice_created = 1;
        return 1;
    }
    rb_waitroom_remove_card(&g->p[seat], cid);
    int stage_placed = 0;
    if (is_stage_dst) {
        int vac = g->baton_last_vacated_area[seat];
        int r = rb_move_place_card_with_stage_choice(
                    g, seat, -1, target, cid, dst, vac, 0, 1,
                    state_change, -1, "discard", 0, 0);
        if (r == 1) {              /* prompt parked; the answer places the card */
            if (budgeted) {
                /* Build the deferred reprompt now (outcomes computed against
                   the budget-filtered remainder, including this card's cost),
                   then restore the SelectPosition prompt as the live one. */
                int seen = 0;
                for (int i = 0; i < g->n_selected_cards; i++)
                    if (g->selected_cards[i] == cid) { seen = 1; break; }
                if (!seen && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    g->selected_cards[g->n_selected_cards++] = cid;
                RbI16Vec out __attribute__((cleanup(choice_discard_free_i16vec))) = {0};
                int rem = -1;
                int out_n = choice_filter_discard_by_budget(
                    self, g, seat, orig_p->cost_total,
                    orig_p->cost_total_op, &out, &rem);
                int remaining = orig_p->count - 1;
                if (remaining < 0) remaining = 0;
                int allow_skip = orig_p->allow_skip;
                /* Rust stage_discard.rs:772-773 guards the deferred reprompt
                   with `remaining > 0`. Surfacing a 0-card reprompt after the
                   final pick left a spurious PD SelectCard:0 and blocked the
                   trigger-batch auto sweep that Rust runs immediately after. */
                if (remaining > 0 && (out_n > 0 || allow_skip)) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, en, 96);
                    RB_TIGHT_HEAP_CHOICE_COPY(pos_p, &g->queue.pending);
                    if (!en || !pos_p) return 1;
#else
                    char en[96];
                    RbChoice pos_local __attribute__((cleanup(rb_choice_cleanup))) = {0};
                    rb_choice_copy(&pos_local, &g->queue.pending);
                    RbChoice *pos_p = &pos_local;
#endif
                    snprintf(en, 96, "Select %d more card(s) from discard%s",
                             remaining, allow_skip ? " (or skip to finish)" : "");
                    choice_build_discard_reprompt(g, orig_p, seat,
                                                 remaining, en, allow_skip, &out);
                    {
                        RbResolverState *dr = rb_cur_resolver(g);
                        if (dr) {
                            rb_choice_copy(&dr->awaiting.discard_def_reprompt, &g->queue.pending);
                            if (rem >= 0) {
                                dr->awaiting.discard_def_reprompt.cost_total = rem;
                                rb_choice_set_str(&dr->awaiting.discard_def_reprompt.cost_total_op, "<=");
                            }
                            dr->awaiting.discard_def_reprompt_active = 1;
                        }
                    }
                    rb_choice_copy(&g->queue.pending, pos_p);
                    g->queue.has_pending = 1;
                    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                    if (rb_debug_enabled("RB_MOVE_DEBUG"))
                        RB_DEBUG_LOG( "[DEF_REPROMPT] stashed budget=%d rem_cards=%d fi=%d\n",
                                rem, remaining, out_n);
                }
            }
            if (self) self->sub_choice_created = 1;
            return 1;
        }
        if (r != 0) {              /* rejected: never leave the card in no zone */
            rb_waitroom_add(&g->p[seat], cid);
            RB_DEBUG_LOG( "[DISCARD_PLACE_FAILED] cid=%d seat=%d dst='%s' — returned to the waitroom\n",
                    cid, seat, dst ? dst : "-");
            return 0;
        }
        stage_placed = 1;
    } else if (!rb_choice_send_to_dst(g, seat, cid, dst)) {
        rb_waitroom_add(&g->p[seat], cid);
        RB_DEBUG_LOG( "[DISCARD_PLACE_FAILED] cid=%d seat=%d dst='%s' — returned to the waitroom\n",
                cid, seat, dst ? dst : "-");
        return 0;
    }
    /* execute_selected_cards_from_zone reaches this destination through
     * util::move_cards, whose successful transfer purges every reveal-snapshot
     * entry for the card (abilities/mod.rs:741-744). The C direct-placement path
     * bypassed that primitive, leaving stale REV/RV entries after a recover. */
    rb_purge_revealed_snapshot(g, cid);
    /* Rust effects/move/handlers.rs:749-784 — the select-answer tail. This
     * path is `execute_selected_cards_from_zone`, NOT `execute_move_cards` and
     * NOT `finalize_card_movement`: it clears each moved card's modifiers
     * (no on_cards_left_zones / gained-ability clear), pushes selection.cards
     * and selection.moved_cards (deduped), applies state_change=="wait" via
     * set_orientation, and pushes a movement event. It does NOT recalculate
     * constants (Rust does that at the caller/phase boundary), so the
     * requires_under_card constant must not be re-applied mid-answer; stage
     * destinations fire their debut inside place_card_with_stage_choice
     * (placement.rs:478). */
    const char *fin_dst = (rb_core_zone_is(dst, RB_CORE_ZONE_EMPTY_AREA) || rb_core_zone_is(dst, RB_CORE_ZONE_SAME_AREA)) ? "stage" : dst;
    rb_mods_clear_card(&g->mods, cid);
    if (rb_effect_state_is(state_change, RB_ES_WAIT)) {
        rb_mods_set_orientation(&g->mods, cid, "wait");
        /* `stage_wait` is the C-only mirror of the orientation modifier
         * (condition.c:1520-1531 documents that the two are the same fact in Rust).
         * The modifier alone leaves every C reader of the raw per-slot flag — live.c
         * :128, dynamic_count.c:168, phase.c:23 — reporting the member as active. */
        RbPlayer *P = &g->p[seat];
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == cid) P->stage_wait[i] = 1;
    }
    choice_moved_push(self, cid);
    choice_selected_push(self, cid);
    /* Also publish into the ENTRY-owned Selection: the resolver copy above dies
       with this answer, while Rust's resolver (and its selection.cards) lives on
       the queue entry across the prompt round trip. The re-prompt's budget
       filter reads this list (stage_discard.rs:520-531). */
    {
        int seen = 0;
        for (int i = 0; i < g->n_selected_cards; i++)
            if (g->selected_cards[i] == cid) { seen = 1; break; }
        if (!seen && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
    /* handlers.rs:772-783 — push_movement_event(cid, zone, dest, cause_cid,
     * cause_pid, effect_only=true); rb_record_card_movement is the folded twin
     * (it also records recently_moved / cards_moved_this_turn). */
    {
        int cause_seat = -1;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[g->queue.cur].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                cause_seat = pid[1] - '1';
        }
        if (cause_seat < 0) cause_seat = 0;
        rb_record_card_movement(g, cid, rb_core_zone_from_source_str("discard"),
                                rb_core_zone_from_source_str(fin_dst), cause_seat, 1);
    }
    /* placement.rs:476-479: a stage destination fires the placed card's own
     * 登場 inside execute_stage_placement_choices (C's
     * rb_move_fire_debut_side_effects; C's rb_move_place_card_with_stage_choice
     * only places). Rust fires it before the tail clear_all_for_card, but in C
     * the debut resolve may run synchronously, so fire after the clear to keep
     * the debut's own modifier grants alive. */
    if (stage_placed) {
        rb_move_fire_debut_side_effects(g, seat, cid, target ? target : "self", "discard");
    }
    return 1;
}

/* choice.rs:1168-1190 `build_reprompt` — the twin of choice_build_reprompt for
 * the WAITROOM path, which unlike the hand-cost re-prompts must carry the
 * whole selection context. The hand twin drops `filtered_indices`,
 * `target_player_id`, `cost_total` and the filters, and the discard path used it
 * anyway, so every re-prompt of a budgeted discard-selection came back
 * UNFILTERED and UNLABELLED: a cost-9 card reappeared as a candidate and the
 * opponent's half lost its seat. */
static void choice_build_discard_reprompt(GameState *g, const RbChoice *ctx, int seat,
                                          int remaining, const char *en, int allow_skip,
                                          const RbI16Vec *fi)
{
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_CHOICE_COPY(ch_heap, ctx);
    if (!ch_heap) return;
#define ch (*ch_heap)
#else
    RbChoice ch_local __attribute__((cleanup(rb_choice_cleanup))) = {0};
    rb_choice_copy(&ch_local, ctx);     /* keep zone / description / filters / cost_total */
#define ch ch_local
#endif
    ch.kind = RB_CHOICE_SELECT_CARD;
    if (!ch.zone || !ch.zone[0]) rb_choice_set_str(&ch.zone, "discard");
    ch.count = remaining > 0 ? remaining : 0;
    ch.allow_skip = allow_skip;
    if (en) rb_choice_set_description(&ch, en);
    ch.route = RB_ROUTE_SELECT_CARDS;
    rb_i16vec_clear(&ch.filtered_indices);
    if (fi && fi->n > 0) rb_i16vec_copy(&ch.filtered_indices, fi);
    if (ctx->target_player_id && ctx->target_player_id[0]) {
        rb_choice_set_str(&ch.target_player_id, ctx->target_player_id);
        rb_choice_set_str(&ch.target, ctx->target_player_id);
    }
    ch.actor = seat;
    rb_choice_move(&g->queue.pending, &ch);
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
#undef ch
}

/* choice.rs:2290-2324 `filter_discard_by_budget` — the re-prompt's candidate
 * list. THREE things were wrong with the call the C made:
 *   - it was fed `pending.count` (how many cards to pick) where Rust reads
 *     `ctx.cost_total` (the cost budget), so "cost 2 or below" became "cost 1 or
 *     below" and a re-prompt filtered on the wrong number entirely;
 *   - it read `g->queue.actor`'s waitroom, so a target="opponent" re-prompt
 *     listed the answering player's cards;
 *   - its `use_budget` test was `op == "<=" || !op`, which is Rust's
 *     `Some(op) => op == "<=", None => cost_total.is_some()` only by accident.
 * Returns the number of surviving indices; *out_remaining is the leftover
 * budget (Rust's `Option<u8>` flattened to -1 when no cost_total is set). */
/* `out` is a caller-owned RbI16Vec (cleared and filled here; released by the
   caller's cleanup(choice_discard_free_i16vec) on every exit path). */
static int choice_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int seat,
                                           int cost_total, const char *cost_total_op,
                                           RbI16Vec *out, int *out_remaining)
{
    int spent = 0;
    /* The cards already paid for this cost live in the ENTRY's selection
       (g->selected_cards, resolver-owned), which choice_sel_n(self) reads
       directly: when selection lived in a per-answer copy it was empty on the
       second prompt, so the re-prompt used to keep the ORIGINAL budget (4)
       instead of the remaining 2
       (Rust optional_energy_deploy_two_total_cost_four_test.rs:164-190). The
       cost is read tolerantly because the full decode can reject a copy id
       whose alias-resolved record fails the heart-length check. */
    {
        for (int i = 0; i < g->n_selected_cards; i++)
            spent += rb_card_cost_by_id((uint32_t)g->selected_cards[i]);
    }
    /* `cost_total > 0 || cost_total_op[0]` is the C's spelling of Rust's
     * `Some(tb)`: rb_emit_choice zeroes the field and the producer only writes
     * it when the ability carries the extra (move.c:510-517), so a bare 0 is the
     * ABSENT case, not a budget of zero. */
    int remaining = -1;
    int use_budget = 0;
    if (cost_total >= 0 && (cost_total > 0 || (cost_total_op && cost_total_op[0]))) {
        use_budget = (cost_total_op && cost_total_op[0]) ? (strcmp(cost_total_op, "<=") == 0) : 1;
        remaining = cost_total - spent;
        if (remaining < 0) remaining = 0;
    }
    if (out_remaining) *out_remaining = remaining;
    int *ids __attribute__((cleanup(choice_discard_free_int))) = NULL;
    int n = choice_discard_waitroom_ids(g, seat, &ids);
    if (n < 0) return 0;
    rb_i16vec_clear(out);
    for (int i = 0; i < n; i++) {
        if (use_budget) {
            /* Tolerant cost read, same reason as the spent loop above: the
               full decode can reject a copy id, and a rejected candidate was
               silently dropped from the re-prompt list. */
            int cost = rb_card_cost_by_id((uint32_t)ids[i]);
            if (cost > remaining) continue;
        }
        rb_i16vec_push(out, i);
    }
    return out->n;
}

/* stage_discard.rs:734-790: the partial-pick re-prompt's candidate list stays
 * within the ORIGINAL prompt's matching set. Rust snapshots matching_ids from
 * ctx.filtered_indices BEFORE the move and then retains only post-move
 * waitroom positions whose card id is in that snapshot; the C's
 * filter_discard_by_budget-only list re-offered every remaining waitroom card
 * (HS-bp2-002 offered pricey/live as PF 0,1,2 instead of PF 2; bp6-005 added a
 * non-matching index too). */
/* `out` and `matching_ids` are caller-owned RbI16Vecs; only `out` is mutated
   (compacted in place) and stays owned by the caller throughout. */
static int choice_filter_reprompt_by_matching(GameState *g, int seat,
                                              const RbI16Vec *matching_ids, int had_filter,
                                              RbI16Vec *out)
{
    if (!had_filter) return out->n;
    int *ids __attribute__((cleanup(choice_discard_free_int))) = NULL;
    int n = choice_discard_waitroom_ids(g, seat, &ids);
    if (n < 0) return 0;
    int w = 0;
    for (int i = 0; i < out->n; i++) {
        int idx = out->v[i];
        if (idx < 0 || idx >= n) continue;
        int cid = ids[idx];
        if (rb_i16vec_contains(matching_ids, cid)) out->v[w++] = (int16_t)idx;
    }
    out->n = w;
    return out->n;
}

/* ── handle_discard_selection (choice.rs:2331) — faithful ──
   is_select_action = collect IDs into selected_cards and reprompt;
   otherwise move from discard/waitroom to dst with budget filtering and
   sub_choice handling. Mirrors Rust branching exactly.

   `sel` / `n_sel` are the WHOLE answer, already ctx.mfi-mapped, exactly as the
   single-index path's `idx` is; n_sel == 0 is the skip. Rust's arm is written
   against `mapped_indices` throughout — `mapped_indices.is_empty()` is the
   empty-pick test (choice.rs:2406), `mapped_indices.len() < ctx.count` is the
   partial test (:2432) and `execute_selected_cards_from_zone(.., &mapped_indices,
   ..)` is the move (:2465, :2599) — so the C's `sel_idx`/`mapped` (a 0-or-1
   stand-in for a count) is what collapsed a count>1 discard pick to one card
   (the "Select 4 card(s) from the waiting room" case: the answer {0,1,2,3}
   placed ONE card and the other three stayed in the waitroom). */
/* stage_discard.rs:565-584 `printed_max`: the printed 「N枚まで」 (max) flag
   lives on the queued select action — the entry's effect itself, its
   compound.select_action, or any sequential step — NOT on the choice. A
   partial pick re-prompt for an 「N枚まで」 select is an OFFER, so the
   re-prompt must be skippable (`skippable = ctx.allow_skip || printed_max`)
   even when the original prompt was not optional. */
int choice_discard_printed_max(GameState *g)
{
    const AbilityEffect *ef = rb_entry_effect(g);
    if (!ef) return 0;
    if (rbe_max_bool(ef)) return 1;
    if (ef->select_action && rbe_max_bool(ef->select_action)) return 1;
    for (int i = 0; i < ef->n_child && i < RB_MAX_CHILD; i++)
        if (ef->child[i] && rbe_max_bool(ef->child[i])) return 1;
    return 0;
}

void choice_discard_selection_indices(RbAbilityResolver *self, GameState *g,
                                             const int *sel, int n_sel) {
    { RbResolverState *dr = rb_cur_resolver(g); if (dr) dr->awaiting.discard_def_reprompt_active = 0; }
    char selbuf[32];
    if (n_sel > 0) snprintf(selbuf, sizeof(selbuf), "%d", sel[0]);
    else selbuf[0] = '\0';
    RB_DEBUG_LOG( "[DISCARD_RESULT] selected=%s n=%d count=%d reprompt=%d pz='%s' pt='%s' ptp='%s' pdesc='%s' nf=%d cl=%d clo='%s' ctot=%d ctoto='%s' grp='%s' ct='%s' route=%d\n",
            n_sel > 0 ? selbuf : "skip", n_sel,
            g->queue.pending.count, rb_resolver_choice_reprompt_pending(g),
            rb_cstr(g->queue.pending.zone), rb_cstr(g->queue.pending.target), rb_cstr(g->queue.pending.target_player_id),
            rb_cstr(g->queue.pending.description), g->queue.pending.filtered_indices.n,
            g->queue.pending.cost_limit, rb_cstr(g->queue.pending.cost_limit_op),
            g->queue.pending.cost_total, rb_cstr(g->queue.pending.cost_total_op),
            rb_cstr(g->queue.pending.filter_group), rb_cstr(g->queue.pending.card_type), (int)g->queue.pending.route);
    int actor = choice_pending_seat(g, g->active);
    int is_skip = (n_sel <= 0);
    int pending_count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    /* Rust's handle_discard_selection branches on `ctx.is_select_action`, a
       property of the CHOICE stamped by its emitter (select / select_cards /
       look_and_select set `.is_select_action(true)`). The C derived it from
       the resume effect's action type and required SELECT_CARDS, so a plain
       `select` effect (zone=waitroom/discard, resume_eff already cleared at
       answer time) fell into the MOVE branch: a skip over a mandatory
       reprompt re-offered the same prompt forever and a partial pick moved
       cards instead of collecting ids. Read the flag the emitter stamped. */
    int treat_as_select = g->queue.pending.is_select_action ||
        (rb_resolver_resume_eff(g) && rb_effect_action_str(rb_resolver_resume_eff(g)) &&
         rb_effect_action_type(rb_resolver_resume_eff(g)) == RB_ACTION_SELECT_CARDS);
    if (treat_as_select) {
        /* is_select_action branch (choice.rs:2339-2399) — every index of the
           answer joins `selection.cards`, then the count decides between the
           re-prompt and finalize_choice. */
        if (!is_skip) {
            int *ids __attribute__((cleanup(choice_discard_free_int))) = NULL;
            int n = choice_discard_waitroom_ids(g, actor, &ids);
            if (n < 0) return;
            for (int a = 0; a < n_sel; a++) {
                int mapped = sel[a];
                if (mapped < 0 || mapped >= n) continue;
                int cid = ids[mapped];
                int dup=0; for(int i=0;i<choice_sel_n(self);i++) if(choice_sel_at(self, i)==cid) dup=1;
                if(!dup) choice_selected_push(self, cid);
            }
            int selected_so_far = choice_sel_n(self);
            if (pending_count>0 && selected_so_far < pending_count) {
                int remaining = pending_count - selected_so_far;
                /* stage_discard.rs:579-580 `skippable = ctx.allow_skip ||
                   printed_max`: an 「N枚まで」 partial-pick re-prompt is an
                   OFFER (skippable), not a quota. The C passed 0 here, so
                   the re-offer became mandatory and a skip re-raised it. */
                int skippable = allow_skip || choice_discard_printed_max(g);
                int *wait_ids __attribute__((cleanup(choice_discard_free_int))) = NULL;
                int wait_n = choice_discard_waitroom_ids(g, actor, &wait_ids);
                if (wait_n < 0) return;
                RbI16Vec out __attribute__((cleanup(choice_discard_free_i16vec))) = {0};
                for(int i=0;i<wait_n;i++){
                    int dup=0; for(int j=0;j<choice_sel_n(self);j++) if(choice_sel_at(self, j)==wait_ids[i]) dup=1;
                    if(!dup) rb_i16vec_push(&out, i);
                }
                int out_n = out.n;
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                if (!en) return;
#else
                char en[80];
#endif
                snprintf(en,80,"Select %d more card(s) from discard from %d remaining", remaining, out_n);
                /* choice.rs:2380-2395 `build_reprompt(ctx, ..)` + 2393
                   `.with_filtered_indices(fi)`: Rust carries the ANSWERED prompt's
                   own seat, budget, card_type and group into the re-offer AND keeps
                   the candidate list it just computed. This arm used to build the
                   re-offer from a zeroed RbChoice, so `out`/`out_n` were computed
                   and then thrown away together with the seat and the filters —
                   every retry offered the whole discard again, so a mandatory
                   multi-pick could never make progress. choice_build_discard_reprompt
                   is the same builder the non-select_action arm below uses and it
                   copies `*ctx`, so the filters survive with the list. */
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_CHOICE_COPY(ctx_heap, &g->queue.pending);
                if (!ctx_heap) return;
                choice_build_discard_reprompt(g, ctx_heap, choice_effect_target_seat(g, actor),
                                              remaining, en, skippable, &out);
#else
                RbChoice ctx __attribute__((cleanup(rb_choice_cleanup))) = {0};
                rb_choice_copy(&ctx, &g->queue.pending);
                choice_build_discard_reprompt(g, &ctx, choice_effect_target_seat(g, actor),
                                              remaining, en, skippable, &out);
#endif
                return;
            }
        }
        rb_resolver_finalize_choice(self);
        return;
    } else {
        /* non-select_action — choice.rs:2395-2612. SEAT, DESTINATION, FILTER and
         * FINALIZER are all threaded the way Rust threads them; see the block
         * comment above the helpers. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_CHOICE_COPY(ctx_heap, &g->queue.pending);
        if (!ctx_heap) return;
#define ctx (*ctx_heap)
#else
        RbChoice ctx_local __attribute__((cleanup(rb_choice_cleanup))) = {0};
        rb_choice_copy(&ctx_local, &g->queue.pending);    /* the prompt as it was answered */
#define ctx ctx_local
#endif
        int seat    = choice_effect_target_seat(g, actor);   /* G6 */
        /* Snapshot both values: they may live in the per-entry resolver state,
           which can move/clear while a nested stage sub-choice is raised before
           the pick is applied below. */
        char dst_buf[32], sc_buf[16];
        snprintf(dst_buf, sizeof dst_buf, "%s", choice_effect_destination(g));
        {
            const char *sc0 = choice_effect_state_change(g);    /* G3 */
            snprintf(sc_buf, sizeof sc_buf, "%s", sc0 ? sc0 : "");
        }
        const char *dst  = dst_buf;
        const char *sc   = sc_buf;
        const char *tpid = (ctx.target_player_id && ctx.target_player_id[0]) ? ctx.target_player_id
                       : ((ctx.target && ctx.target[0]) ? ctx.target : "self");
        int *ids __attribute__((cleanup(choice_discard_free_int))) = NULL;
        int n = choice_discard_waitroom_ids(g, seat, &ids);
        if (n < 0) return;
        RbI16Vec matching_ids __attribute__((cleanup(choice_discard_free_i16vec))) = {0};
        if (ctx.filtered_indices.n > 0) {
            for (int i = 0; i < ctx.filtered_indices.n; i++) {
                int fi = ctx.filtered_indices.v[i];
                if (fi >= 0 && fi < n) rb_i16vec_push(&matching_ids, ids[fi]);
            }
        }

        /* choice.rs:2401-2431 — an empty pick must NEVER satisfy a MANDATORY
         * selection: re-offer the SAME choice (count, filters, seat and budget
         * included) so the player can pick a legal target. The re-offer used to
         * be built from a zeroed RbChoice, so the retry lost the card_type /
         * cost_limit / group filter AND the seat label. Rust's test is
         * `mapped_indices.is_empty()`; the C's per-index spelling of it was
         * "this one index is out of range". */
        int any_in_range = 0;
        if (!is_skip)
            for (int a = 0; a < n_sel; a++)
                if (sel[a] >= 0 && sel[a] < n) { any_in_range = 1; break; }
        /* …but only when there IS something legal to pick. The re-offer's own
           purpose is "so the player can pick a legal target"; over a pool where
           no card can ever be picked it re-raises the identical prompt and the
           answerer (AI or player) can only answer empty again -- an infinite
           loop with no state change. MEASURED: match_runner's AI-vs-AI match
           spun on `[DISCARD_RESULT] selected=skip n=0 count=1 ... nf=0` until
           the step cap, so rb_match_run_ai never reported a terminal result.
           Rust cannot spin here only because its AI never answers this shape
           empty; the handler's literal re-offer is the same loop. Falling
           through runs the normal complete/empty-pick epilogue
           (choice.rs:2581-2611), which is what an unsatisfiable pick resolves
           to. */
        int pickable = 0;
        for (int i = 0; i < n && !pickable; i++)
            pickable = choice_discard_pick_legal(&ctx, ids[i]);
        /* Rule 9.6.3.1: choosing not to select is not allowed when a target
           can be selected, so the mandatory empty answer is re-offered rather
           than resolved. */
        /* Q123 (stage_discard.rs:679-684): the ability is usable with an empty
           waiting room, but when at least one live card is there the pick is
           mandatory -- an empty answer is re-offered, never resolved. */
        if (!any_in_range && !allow_skip && pickable) {
            char en[64];
            snprintf(en, sizeof(en), "Select %d card(s) from the waiting room", pending_count);
            choice_build_discard_reprompt(g, &ctx, seat, pending_count, en, 0, NULL);
            return;
        }

        /* choice.rs:2432-2611. `mapped_indices` is the answered index list
         * after `ctx.mfi` (map_choice_index, already applied by
         * rb_resolver_handle_select_card), and `mapped_indices.len()` is how
         * Rust decides partial-vs-complete AND how many cards the move takes.
         * The C's `mapped = (sel_idx < n) ? 1 : 0` was that same test spelled as
         * a 0-or-1 count, which is the whole reason a count>1 discard pick
         * placed exactly one card. Every named card is resolved against the
         * waitroom snapshot FIRST (the moves below shrink it), and a pick the
         * prompt's own filter rejects is not a legal answer. */
        int *picked __attribute__((cleanup(choice_discard_free_int))) =
            (int *)rb_malloc((size_t)(n_sel > 0 ? n_sel : 1) * sizeof(int));
        if (!picked) return;
        int mapped = 0;
        if (!is_skip) {
            for (int a = 0; a < n_sel; a++) {
                int idx = sel[a];
                if (idx < 0 || idx >= n) continue;
                int cid = ids[idx];
                if (choice_discard_pick_legal(&ctx, cid)) picked[mapped++] = cid;
                else RB_DEBUG_LOG( "[DISCARD_PICK_REJECTED] cid=%d idx=%d — fails the prompt's filter\n",
                             cid, idx);
            }
        }
        RB_DEBUG_LOG( "[DISCARD_PICK] answering=%d n_answered=%d seat=%d first=%d available=%d count=%d mapped=%d "
                "sub_choice=%d dst='%s' state_change='%s' p0_discard=%d p1_discard=%d\n",
                actor, n_sel, seat, (mapped > 0 ? sel[0] : -1), n, pending_count, mapped, self->sub_choice_created,
                dst ? dst : "-", sc ? sc : "-", g->p[0].discard.n, g->p[1].discard.n);

        if (pending_count > 0 && mapped > 0 && mapped < pending_count) {
            /* PARTIAL pick — choice.rs:2432-2579. Move everything the answer
             * named (Rust hands `&mapped_indices` to
             * execute_selected_cards_from_zone as one batch), then re-offer for
             * the remainder out of the BUDGET-filtered remainder of the TARGET
             * seat's waitroom. */
            if (choice_discard_maybe_prompt_deck_order(self, g, seat, picked, mapped, dst))
                return;
            for (int a = 0; a < mapped; a++) choice_discard_move_card(self, g, seat, picked[a], dst, sc, tpid);
            int remaining = pending_count - mapped;
            if (self->sub_choice_created) {
                self->sub_choice_created = 0;
                /* Budgeted stage placement already stashed its deferred
                   reprompt in s_discard_def_reprompt; leave the live
                   SelectPosition prompt untouched. */
                { RbResolverState *dr = rb_cur_resolver(g); if (dr && dr->awaiting.discard_def_reprompt_active) return; }
                if (remaining > 0) {
                    RbI16Vec out __attribute__((cleanup(choice_discard_free_i16vec))) = {0};
                    int rem = -1;
                    int out_n = choice_filter_discard_by_budget(self, g, seat,
                                    ctx.cost_total, rb_cstr(ctx.cost_total_op), &out, &rem);
                    out_n = choice_filter_reprompt_by_matching(g, seat, &matching_ids,
                                    ctx.filtered_indices.n > 0, &out);
                    if (out_n > 0 || allow_skip) {
#ifdef RB_PROFILE_TIGHT
                        RB_TIGHT_HEAP_ARRAY(char, en, 96);
                        if (!en) return;
#else
                        char en[96];
#endif
                        snprintf(en, 96, "Select %d more card(s) from discard%s",
                                 remaining, allow_skip ? " (or skip to finish)" : "");
                        /* choice.rs:2507-2523 parks this as `awaiting.reprompt`
                         * and leaves the pending actions alone. */
                        choice_build_discard_reprompt(g, &ctx, seat, remaining, en,
                                                      allow_skip, &out);
                        if (rem >= 0) g->queue.pending.cost_total = rem;
                        self->has_pending_reprompt_choice = 1;
                    }
                }
                return;
            }
            /* choice.rs:2528-2574 — the budget-filtered re-prompt. */
            {
                RbI16Vec out __attribute__((cleanup(choice_discard_free_i16vec))) = {0};
                int rem = -1;
                (void)choice_filter_discard_by_budget(self, g, seat,
                                ctx.cost_total, rb_cstr(ctx.cost_total_op), &out, &rem);
                (void)choice_filter_reprompt_by_matching(g, seat, &matching_ids,
                                ctx.filtered_indices.n > 0, &out);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 96);
                if (!en) return;
#else
                char en[96];
#endif
                snprintf(en, 96, "Select %d more card(s) from discard%s",
                         remaining, allow_skip ? " (or skip to finish)" : "");
                choice_build_discard_reprompt(g, &ctx, seat, remaining, en, allow_skip, &out);
                if (rem >= 0) g->queue.pending.cost_total = rem;
            }
            return;
        }

        /* stage_discard.rs:680: an answer whose picks all fail the prompt's
           filter leaves mapped == 0, which must never satisfy a mandatory
           (allow_skip == 0) prompt when legal targets exist. */
        if (mapped == 0 && !allow_skip && pickable) {
            char en[64];
            snprintf(en, sizeof(en), "Select %d card(s) from the waiting room", pending_count);
            choice_build_discard_reprompt(g, &ctx, seat, pending_count, en, 0, NULL);
            return;
        }

        /* COMPLETE (or empty) pick — choice.rs:2581-2611. */
        if (mapped > 0) {
            if (choice_discard_maybe_prompt_deck_order(self, g, seat, picked, mapped, dst))
                return;
            for (int a = 0; a < mapped; a++) {
                int done = choice_discard_move_card(self, g, seat, picked[a], dst, sc, tpid);
                RB_DEBUG_LOG( "[DISCARD_MOVE] selected=%d of %d available=%d moved=%d destination=%s "
                        "state_change=%s seat=%d\n",
                        picked[a], mapped, n, done, dst ? dst : "-", sc ? sc : "-", seat);
            }
            /* Do NOT clear the flag: finalize_choice reads it to decide whether
               the prompt this answer just raised survives (choice/mod.rs:240-249
               `sub_choice` ? `self.awaiting.choice` is kept). Clearing it here
               made every sub-choice raised by this handler look like a stale
               prompt and finalize_choice wiped it (measured F2/F6: the
               deck_top_or_bottom choice vanished unanswered and the taken card
               was placed nowhere). */
            if (self->sub_choice_created) return;
        }
        rb_resolver_handle_selection_epilogue(self, g);
#undef ctx
    }
}

/* Single-index entry point, kept for the exported signature rabuka.h declares
   (and for the one caller in this file that only ever has one index). It is a
   thin wrapper: `sel_idx` is already ctx.mfi-mapped by
   rb_resolver_handle_select_card, exactly as the multi-index caller's list is. */
void rb_resolver_handle_discard_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int sel_idx = selected ? atoi(selected) : -1;
    choice_discard_selection_indices(self, g, sel_idx >= 0 ? &sel_idx : NULL,
                                     sel_idx >= 0 ? 1 : 0);
}

void clear_choice_options(GameState *g) {
    rb_resolver_choice_options_clear(g);
}

void emit_choice_reprompt(GameState *g) {
    int n_opts = rb_resolver_choice_options_count(g);
    if (!g || n_opts <= 0) return;
    int actor = choice_master_seat(g, g->active);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL,
                   n_opts, 1, "choice");
    rb_choice_set_description(&g->queue.pending, "Choose another effect, or skip to finish");
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_CONDITIONAL_CHOICE);
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    rb_resolver_store_pending_choice(g);
    RB_DEBUG_LOG( "[CHOICE_REPROMPT_STORED] pending=%d actor=%d options=%d\n",
            rb_has_pending_choice(g), g->queue.pending.actor, n_opts);
}

void rb_resolver_handle_selection_epilogue(RbAbilityResolver *self, GameState *g) {
    if (!self || !g) return;
    int n_opts = rb_resolver_choice_options_count(g);
    int reprompt_pending = rb_resolver_choice_reprompt_pending(g);
    RB_DEBUG_LOG( "[CHOICE_EPILOGUE] pending=%d options=%d reprompt=%d queue_actions=%d resolver_pending=%d\n",
            rb_has_pending_choice(g), n_opts, reprompt_pending,
            rb_queue_has_pending_actions(g), self->has_pending_choice);
    if (reprompt_pending)
        RB_DEBUG_LOG( "[CHOICE_EPILOGUE] pending=%d options=%d\n",
                rb_has_pending_choice(g), n_opts);
    if (reprompt_pending) {
        rb_clear_pending_choice(g);
        if (n_opts > 0) {
            emit_choice_reprompt(g);
            return;
        }
        clear_choice_options(g);
    }
    if (rb_queue_has_pending_actions(g) && !rb_has_pending_choice(g) && !self->has_pending_choice) {
        rb_resolver_clear_choice_meta(self);
        /* Rust clear_choice_state without dropping pending_choice (but epilogue only when none) */
        self->has_pending_choice = 0;
        rb_resolver_resume_pending_actions(self);
        return;
    }
    rb_resolver_finalize_choice(self);
}

/* Faithful port of choice.rs:2375 handle_select_target — routes via choice_card_no and SelectTargetKind */
