/* choice/choice_resume.c — the continuation state machine and answer router:
   deferred gate, choice_answer_* handlers, resume mode ladder and
   rb_resume_with_choice_indices_impl, split out of choice.c. */

#include "choice_internal.h"

/* ── the MoveCardsPosition answer ────────────────────────────────────────────
   Rust dispatches a position answer on the CHOICE KIND, never on a resume mode
   (result_handlers.rs:233-238 matches
   `(Choice::SelectPosition{..}, PositionSelected{..})`), so this ONE handler
   serves both C routes that can carry a SelectPosition: the mode==1 producer
   park (move.c:1813) and the generic kind switch. */
static const char *choice_stage_position_name(const RbChoice *saved, int answer_idx)
{
    /* turn/actions/mod.rs:1453-1470: the INDICES answer channel (the one the C
       answer path uses) is an ORDINAL into the offered position CSV, which this
       producer parks in pending.target ("center,right_side" when the left slot
       is occupied), then normalized to the canonical area names. Only the
       card_id channel (mod.rs:1471-1483) uses the GLOBAL [left,center,right]
       slots. The old body always used the global mapping, so answer 0 on a
       "center,right_side" offer placed the member LEFT -- on top of the
       occupant (measured S: 矢澤にこ was evicted from the left area). */
    static char out[32];
    if (answer_idx < 0) return "center";
    const char *offered = saved && saved->target[0] ? saved->target : NULL;
    if (offered) {
        int k = 0;
        const char *p = offered;
        while (p && *p) {
            const char *comma = strchr(p, ',');
            int len = comma ? (int)(comma - p) : (int)strlen(p);
            while (len > 0 && (*p == ' ' || *p == '\t')) { p++; len--; }
            while (len > 0 && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
            if (k == answer_idx) {
                if (len > (int)sizeof(out) - 1) len = (int)sizeof(out) - 1;
                memcpy(out, p, (size_t)len);
                out[len] = '\0';
                if (!strcmp(out, "left_side")) strcpy(out, "left");
                else if (!strcmp(out, "right_side")) strcpy(out, "right");
                return out;
            }
            k++;
            if (!comma) break;
            p = comma + 1;
        }
        return "center";
    }
    if (answer_idx == 0) return "left";
    if (answer_idx == 1) return "center";
    if (answer_idx == 2) return "right";
    return "center";
}

static void choice_apply_move_cards_position(GameState *g, int actor, int host,
                                             const RbChoice *saved, int answer_idx,
                                             const AbilityEffect *cont, int cont_from)
{
    if (!g) return;
    /* The MoveCardsPosition context the producer parked: target rides in
       target_player_id, source_zone in resume_draw_source, state_change in
       resume_move_state (rb_move_place_card_with_stage_choice, move.c). */
    const char *target = (saved && saved->target_player_id[0]) ? saved->target_player_id : "self";
    const char *src_zone = rb_resolver_draw_source(g)[0] ? rb_resolver_draw_source(g) : "stage";
    char sc_buf[16];
    {
        const char *sc0 = rb_resolver_move_state(g)[0] ? rb_resolver_move_state(g) : NULL;
        snprintf(sc_buf, sizeof sc_buf, "%s", sc0 ? sc0 : "");
    }
    const char *state_change = sc_buf[0] ? sc_buf : NULL;
    rb_move_handle_select_position(g, actor, choice_stage_position_name(saved, answer_idx),
                                   host, target, src_zone, state_change);
    /* Rust stage_discard.rs:826 `self.awaiting.reprompt`: once the position
       sub-choice has placed the card (and nothing deeper is pending), surface
       the deferred budget-filtered reprompt instead of continuing the tail. */
    {
        RbResolverState *dr = rb_cur_resolver(g);
        if (!rb_has_pending_choice(g) && dr && dr->awaiting.discard_def_reprompt_active) {
            dr->awaiting.discard_def_reprompt_active = 0;
            g->queue.pending = dr->awaiting.discard_def_reprompt;
            g->queue.has_pending = 1;
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[DEF_REPROMPT] surfaced count=%d cost_total=%d\n",
                        dr->awaiting.discard_def_reprompt.count,
                        dr->awaiting.discard_def_reprompt.cost_total);
            return;
        }
    }
    /* handle_select_position returns into provide_choice_result, which then
       runs resume_pending_actions (choice.rs:108-126) — Rust's ONE consumer of
       the parked tail. rb_move_handle_select_position fires the placed card's
       登場 first (mod.rs:2423), which is what raises the NEXT prompt, so the
       tail is resumed only when nothing is pending. */
    if (!rb_has_pending_choice(g))
        rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
}

/* The mover-answer continuation lives in look.c (it owns the looked-at pool
   state); declared here the way this tree declares cross-TU helpers. */
extern void rb_look_resume_move_answer(GameState *g, int owner, const int *indices, int n_indices);
/* The fully-drained trigger-batch tail (game_state_abilities.c). Not in
   include/rabuka.h; declared here the same way. */
extern void rb_batch_end_cleanup(GameState *g);

/* Retire the single-slot continuation when it points INTO a keepalive tree that
 * is about to be released. The slot is a raw AbilityEffect* (Rust's counterpart
 * is an owned Arc in the resolver's in-flight state), so releasing the tree
 * without retiring the slot leaves a dangling pointer that a later answer reads
 * (choice_deferred_gate_armed reads cont->action). See the note at the call
 * site in the resume tail, and rb_effect_tree_contains (core/alloc.c) for the
 * containment walk that mirrors the tree's own free list.
 *
 * Declared locally in engine.c, which has the second release site (the inline
 * activation teardown), the way this tree declares cross-TU helpers. */
/* rb_retire_dangling_continuation DELETED: no raw resume_parent slot remains;
   pending_actions holds owned deep clones independent of keepalive trees. */

/* Rust stage_discard.rs:677 / choice/mod.rs:263-274 vs select_card.rs:651-664.
   An empty answer to a skippable SelectCard in discard/waitroom OR a
   looked_at (look_and_select) pool goes through finalize_choice ->
   resume_pending_actions, so a sequential's remaining steps still run:
   Ruby PL!S-pb2-018-P＋ "recover up to 2 own CYaRon! lives, then
   opponent's" must still offer the opponent's prompt when the first is
   declined, and PL!N-bp3-028-L's look-1/keep-or-discard followed by
   "reveal deck top, score +1 if live" must still reveal on a skip.
   Rust handle_looked_at_selection (select_card.rs:1150-1290) never calls
   take_pending_actions on an empty answer; only handle_hand_selection
   (:655-665) and handle_general_skip (result_handlers.rs:98) do. Hand,
   revealed_cards and energy prompts keep the drop-the-tail behavior. */
static int choice_empty_select_cards_drops_tail(const RbChoice *ch)
{
    if (!ch || !ch->allow_skip) return 0;
    if (ch->zone[0] && strcmp(ch->zone, "discard") &&
        strcmp(ch->zone, "waitroom") && strcmp(ch->zone, "looked_at"))
        return 1;
    if (choice_target_kind(ch->target) == RB_CTK_OPPONENT) return 1;
    return 0;
}

/* R4c-3: shared context for the typed choice-answer handlers below (mirrors
   Rust's AbilityResolver::handle_* + ExecutionContext). The handlers are the
   former rb_resume_with_choice_indices_impl switch arms, moved verbatim so
   each variant has ONE named handler to diff against Rust. */
typedef struct RbAnswerCtx {
    GameState *g;
    RbAbilityResolver *self;
    const RbChoice *saved_pending;
    const int *selected_indices;
    int n_indices;
    int selected_idx;
    const char *selected;
    int was_skip;
    int actor;
    int host;
    int entry_actor;
    AbilityEffect *eff;
    AbilityEffect *def;
    AbilityEffect *target_selection_eff;
    const AbilityEffect *cont;
    int cont_from;
    int is_cost;
    const int *sel_multi;
    int n_sel_multi;
    int resume_tail;
} RbAnswerCtx;

/* R4c-3: typed SelectCard answer handler (mirrors Rust result_handlers.rs
   SelectCard dispatch -> handle_select_card). */
static void choice_answer_select_card(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int n_indices = c->n_indices;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    int is_cost = c->is_cost;
    AbilityEffect *def = c->def;
    AbilityEffect *target_selection_eff = c->target_selection_eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    const int *sel_multi = c->sel_multi;
    int n_sel_multi = c->n_sel_multi;
    g->queue.pending = saved_pending;
    g->queue.has_pending = 1;
    /* Faithful handle_select_card dispatch: reveal and hand-cost selections
        are applied directly by the handler (which moves cards / records the
        cost result). Plain selects still re-run the deferred effect, because
        in the C engine the deferred effect performs the actual zone move
        based on the chosen index — the engine models selection via
        deferred re-execution rather than the handler doing the move. */
    const char *pzone = g->queue.pending.zone[0] ? g->queue.pending.zone : "hand";
    int cur = g->queue.cur;
    int eff_started = (cur >= 0 && cur < RB_QUEUE_DEPTH) ? g->queue.entries[cur].effect_started : 0;
    char ca[48]; ca[0] = '\0';
    int from_debut = 0;
    int hc = rb_queue_cost_action_for_choice(g, &saved_pending, ca, sizeof(ca), &from_debut);
    /* The reveal arm answers in the handler (it records the revealed
       cards and decrements the re-prompt), so the deferred effect must
       NOT be re-run underneath it.  Same gate as
       rb_resolver_handle_select_card: the producer's flag first, the
       legacy target/zone substring second. */
    int rev = choice_is_reveal_prompt(&saved_pending) ||
              choice_reveal_is_legacy_text(&saved_pending);
    /* `cost_hand` means the handler just paid a hand COST, so the ability
       must not be resolved twice. A QUEUED ability carries itself in
       queue.entries[cur] and advances cost -> effect inside
       rb_drain_ability_queue, which is why the deferred continuation was
       skipped there. The inline 登場 loop has no entry at all, so
       queue.deferred IS its only execution context and Rust's
       `run_ability_effect` (engine.rs:267-286, reached once
       run_effect_gates has no gate left to stop it) is exactly this
       `rb_execute_effect_ex`. */
    int cost_hand = (!eff_started && hc && !strcmp(pzone, "hand") && !from_debut);
    int sel_before = g->n_selected_cards;
    /* Rust dispatches the WHOLE answer (result_handlers.rs:41-65 copies
       `indices.to_vec()`), so an answer naming more than one card must
       not be collapsed to indices[0]. `selbuf`/`selected` above only
       ever carry the first pick, which is what makes the single-index
       handler below re-prompt for the remainder — or, on the arms that
       do not re-prompt at all (the energy placements), silently drop
       every pick but the first. Give the multi-index port the mapped
       list first; it declines (returns 0) for the zones it does not
       cover, and then the single-index path runs exactly as before. */
    int multi = 0;
    if (!was_skip && n_indices > 1) {
        multi = choice_handle_multi_indices(&self, g, &saved_pending,
                                            sel_multi, n_sel_multi);
        if (multi) {
            if (multi < 0) { RB_DEBUG_LOG( "[SELECT_CARD_MULTI] required hand selection was empty\n"); }
            else RB_DEBUG_LOG( "[SELECT_CARD_MULTI] n=%d count=%d zone=%s target=%s\n",
                         n_sel_multi, saved_pending.count, saved_pending.zone,
                         saved_pending.target);
        } else {
            /* not one of the arms it covers: restore the pending choice
               for the single-index handler. */
            g->queue.pending = saved_pending;
            g->queue.has_pending = 1;
        }
    }
    if (!multi) {
        /* Rust answering_effect -> owner.of_pending_choice: the handler runs
           after the answer wrapper already cleared resume_eff/deferred_eff, so
           hand it the captured answering effect for the duration of the call. */
        RbResolverState *ans_r = rb_cur_resolver(g);
        const AbilityEffect *prev_answering = ans_r ? ans_r->in_flight.answering_eff : NULL;
        if (ans_r && !prev_answering) {
            const AbilityEffect *answer_eff = c->eff ? c->eff : def;
            if (answer_eff) ans_r->in_flight.answering_eff = answer_eff;
        }
        int rc = rb_resolver_handle_select_card(&self, g, selected);
        if (ans_r && !prev_answering) ans_r->in_flight.answering_eff = NULL;
        /* choice.rs:1205-1207 — `handle_hand_selection` returns Err for a
           MANDATORY pick answered with NO cards, before any re-prompt, and
           that Err propagates out of `resume_queue_with_choice`, so the
           resolution ends with no prompt outstanding. The C spells the Err as
           `return -1`, which on its own leaves the answered prompt in place
           — and now that the decline arms above no longer intercept a
           mandatory empty answer, a harness that keeps answering empty
           re-answered the same prompt for ever (measured: target_selection
           looped on `[RESUME_ANY] kind=1 zone=hand ... idx=-1` until the
           run was cut off). Take the prompt down the way the error path
           does. */
        if (rc < 0 && rb_has_pending_choice(g))
            rb_clear_pending_choice(g);
    }
    if (rb_debug_enabled("RB_DRAIN_TRACE") && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        RB_DEBUG_LOG( "[ANSWER_OPTRES] after_select cur=%d optres=%d cost_paid=%d eff_started=%d pending=%d\n",
                g->queue.cur, g->queue.entries[g->queue.cur].optional_cost_result,
                g->queue.entries[g->queue.cur].cost_paid,
                g->queue.entries[g->queue.cur].effect_started,
                rb_has_pending_choice(g));
    if (rb_has_pending_choice(g) && def) rb_resolver_set_deferred_eff(g, def);
    if (!was_skip && target_selection_eff && !rb_has_pending_choice(g)) {
        /* Rust misc.rs:1412-1413: the effect parked for a target-selection prompt
           is the effect with target_count REMOVED, so re-running it applies the
           resource to the member the player just picked (Rust misc.rs:1840-1841)
           rather than re-deriving targets from the stage. Only clear it when this
           answer actually produced a new selection; otherwise the saved effect
           still carries its own target_count limit and must keep it. */
        RB_DEBUG_LOG( "[TSAVE_RUN] sel_before=%d now=%d eff_action='%s' host=%d\n",
                sel_before, g->n_selected_cards,
                rb_effect_action_str(target_selection_eff) ? rb_effect_action_str(target_selection_eff) : "-", host);
        if (g->n_selected_cards > sel_before)
            stage_saved_effect_clear_target_count(target_selection_eff);
        /* entry_actor, not the answering seat: the saved effect belongs
           to the ABILITY, so its target resolution keys on the ability
           owner. With an opponent-answered prompt (Q118 step 2) the
           answer's seat is the opponent, and running the saved effect
           as them moved the wrong side's card (parity_sequential H:
           "at least one live card left the waitroom" failed and the H5
           census grew by 2). Rust's spawn_context is the effect's own
           target, not the answerer. */
        rb_execute_effect_ex(g, entry_actor, target_selection_eff, host);
        rb_effect_free(target_selection_eff);
        rb_resolver_set_target_selection_eff(g, NULL);
        /* NOT cleared: Rust's Selection.cards is owned by the
           RESOLUTION and survives the saved effect's re-run
           (ability/choice/mod.rs resume_pending_actions; the pool is
           reset when the next entry starts, queue.rs). Clearing it here
           made the very next sequential sub-action blind to the pick:
           parity_cce_gaps a8's heart step re-prompted (and then fell
           through to the opponent's same-name copy because the
           rejected pick left no selection). */
    } else if (was_skip && target_selection_eff) {
        /* A skip DROPS the parked action in Rust: handle_general_skip
           takes and drops the entry's pending actions
           (result_handlers.rs:93-101), so the saved effect must not
           survive to a later answer -- it is a raw deep clone the
           answer arm owns. */
        rb_effect_free(target_selection_eff);
        rb_resolver_set_target_selection_eff(g, NULL);
    }
    /* choice.rs:277-286 finish_sequential_cost — answering the FIRST
       leg of a half-paid SequentialCost (e.g. Eri PL!-PR-023-PR ab#1's
       「メンバー1人をウェイトにし、手札を1枚控え室に置く」) must pay
       the remaining legs BEFORE the deferred effect runs. Without
       this the trailing hand-discard leg was skipped (3 kidou tests). */
    if (!was_skip) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(g);
        if (rb_has_pending_choice(g) && def) rb_resolver_set_deferred_eff(g, def);
    }
    if (!was_skip && def && !rev && !cost_hand && !rb_has_pending_choice(g)) {
        RB_DEBUG_LOG( "[RESUME_EXEC] def=%p action=%s is_cost=%d host=%d entry_actor=%d activating=%d pid='%s' cpid='%s'\n",
                (void *)def, rb_effect_action_str(def) ? rb_effect_action_str(def) : "-", is_cost, host, entry_actor,
                g->activating_card,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].player_id : "?",
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].choice_player_id : "?");
        if (is_cost) rb_pay_cost(g, entry_actor, def);
        else         rb_execute_effect_ex(g, entry_actor, def, host);
    }
    if (target_selection_eff && !rb_has_pending_choice(g)) {
        /* DEFECT, FIXED. This used to be
               g->queue.cur++;
               g->queue.n_entries = 0;
           and both halves were wrong.

           What Rust does at this arm: nothing to `entries`, and
           `current_index` moves only because the ENTRY completes.
           The prompt is `Choice::SelectCard` with `is_select_action`,
           so handle_select_card records the picked cards and then
           dispatches on the DECLARED intent, where
           `StageSelectIntent::CollectTargets => return Ok(())`
           (choice.rs:2202-2204) is a bare return; provide_choice_result
           (choice.rs:306-323) is `dispatch_choice_result` and nothing
           more. The target_count-REMOVED clone the producer parked as
           pending_actions[0] (effects/target.rs:347-352) is what runs
           next, via resume_pending_actions — not a queue-shape change.

           What the C's line did instead: destroyed EVERY entry — the other
           seat's entries and any entry parked mid-resolution behind an
           open prompt — by lowering `n_entries` without running a drop.
           An entry OWNS its `pending_actions` deep clones
           (entry_clear_pending_actions is the C's `Vec::retain` drop),
           so every dropped entry leaked them; and the preceding `cur++`
           was left one past a zero-length queue.

           The fix is `complete_current` (queue.rs:437-451): mark THIS
           entry completed, set Idle, `current_index += 1` — nothing else.
           It is deliberately NOT paired with `clear_completed` here:
           Rust performs that reclamation at ONE site, abilities.rs:1901,
           which the C already reproduces at
           core/game_state_abilities.c:2676. Running it here as well was
           measured and is a regression — it retires the surviving
           entries' queue position early and costs +7 on parity_cce_gaps
           (a20_other_same_name and a7_q30_only_one_buffed stop selecting
           ONE target and start applying to all candidates). Leaving the
           completed entry in place until abilities.rs:1901 is what lets
           the owned deep clones be freed by a real retain-drop instead of
           leaked, and `cur` is never left dangling because `n_entries`
           still describes a queue the increment is inside.

           Guarded on `!rb_has_pending_choice(g)`: when re-running the
           saved effect raises ANOTHER prompt the entry is NOT finished
           (resume_pending_actions stamps effect_started and returns,
           choice.rs:122-130), and Rust refuses to complete for exactly
           that reason ("skipping complete_current — pending choice
           exists", turn/actions/mod.rs:1552-1557). The old
           unconditional truncation destroyed the queue in that case too,
           with the open prompt still riding on it. */
        if (rb_queue_has_pending_actions(g)) {
            /* Rust's resume_pending_actions runs the parked list in
               ORDER: the saved primary first (just above), then the
               tail -- here the conditional's `finish` clone
               (conditional_on.rs:39-45). Completing the entry at this
               point ORPHANED that tail: MEASURED on Burn!! (PL!N-bp7-
               029-L), the under-cards moved at TSAVE_RUN and the
               score condition had already been dropped, so it read
               moved_n=0 and never scored (Rust
               live_success_under_member_count_score_test.rs:70-90
               expects +1). */
            rb_queue_resume_pending_actions(g);
        } else {
            rb_queue_complete_current(g);
        }
    }
    /* Rust handle_general_skip (result_handlers.rs:93-101) TAKEs and
       DROPS the parked pending actions on a skippable SelectCard
       answered with nothing: `gs.ability_queue.take_pending_actions();`
       then clear_choice_state + resume_execution (a no-op for every
       context but LookAndSelect). The C instead ran the batch through
       the continuation, executing the ability's remaining steps AFTER
       the player declined (parity_jidou leaves_stage declined position
       change: a sequential ran on the skip and re-opened a choice). A
       mandatory SelectCard answered empty is CardSelected([]), not
       Skip (see the `decline` note above), so allow_skip is the test. */
    if (was_skip && choice_empty_select_cards_drops_tail(&saved_pending)) {
        /* Rust select_card.rs:651-664 hand-zone empty answer TAKEs and
           DROPS the parked pending actions on a skippable SelectCard
           answered with nothing, then resume_execution runs with an
           EMPTY continuation. The C has a second route for the same
           tail -- the `cont` sibling walk below -- so taking the batch
           is not enough: the walk re-ran re_yell/perform_yell after the
           declined optional discard (parity_jidou_move_yell
           daisuki_skip_discard_no_re_yell: got 1 expected 0). Retire
           cont only when something was actually taken, so a take on an
           empty batch cannot change a caller that needs the fallback. */
        if (rb_queue_take_pending_actions(g) > 0)
            cont = NULL;
        /* A skipped skippable SelectCard drops its parked effect too: the
           gain_ability / target producer parks the effect in queue.deferred
           (ability_effects.c), and leaving it there re-entered the effect and
           re-opened the target prompt after the decline (Q315-style optional
           stage picks). Rust handle_general_skip clears pending_actions. */
        rb_resolver_set_deferred_eff(g, NULL);
    }
    /* choice.rs:277-286 finish_sequential_cost — on the FIRST leg of a
       half-paid SequentialCost, pay the remaining sub-costs BEFORE
       the sibling continuation runs the ability's effect (Eri
       PL!-PR-023-PR ab#1's trailing hand discard). A leg that opens
       its own prompt sets has_pending and suppresses cont below. */
    if (!was_skip) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(g);
    }
    if (!rb_has_pending_choice(g)) {
        if (rb_debug_enabled("RB_TRACE_PENDING"))
            RB_DEBUG_LOG( "[CONT_SIB] cont=%p cont_from=%d rev=%d def=%p action='%s'\n",
                    (void *)cont, cont_from, rev, (void *)def,
                    def && rb_effect_action_str(def) ? rb_effect_action_str(def) : "-");
        rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
    }
    c->cont = cont;
#undef saved_pending
#undef self
}

/* R4c-3: typed SelectTarget answer handler (mirrors Rust
   result_handlers.rs SelectTarget dispatch -> handle_select_target). */
static void choice_answer_select_target(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    int selected_idx = c->selected_idx;
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    AbilityEffect *eff = c->eff;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    RbChoiceTargetKind tck = choice_target_kind(saved_pending.target);
    /* select_number is Rust's SelectTarget { target: "choice_string" }:
       the chosen number store + clear + resume lives in
       rb_resolver_handle_number_selection. */
    if (tck == RB_CTK_CHOICE_STRING) {
        rb_resolver_handle_number_selection(g, was_skip ? -1 : selected_idx);
        return;
    }
    if (rb_debug_enabled("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[SEL_TGT_CASE] target='%s' skip=%d sel='%s'\n",
                saved_pending.target, was_skip, selected ? selected : "-");
    /* record the chosen target via the handler, then run the deferred
        effect that consumes it (C models target selection via deferral). */
    /* 「自分または相手」 needs the continuation that was parked with the
       prompt: choice.rs:2856-2907 reads `steps.first()` AFTER the answer
       and applies it with set_chosen_target, and the C's twin is the
       `self_or_opponent` arm at choice.c:3855-3870, which reads
       `rb_resolver_resume_eff(g)` for the seat and for the child it parks with
       rb_queue_set_pending_actions. `rb_resolver_resume_eff(g) = NULL` below the
       `rb_clear_pending_choice` call (choice.c:4795) ran BEFORE this
       dispatch, so the branch always read NULL and could never fire:
       neither rb_set_chosen_target nor rb_queue_set_pending_actions reached
       the chosen seat. Re-park the pointer captured at the top of this
       function for exactly that route and take it straight back afterwards,
       so every other reader still sees the cleared state.
       executor.c still needs its own half — `choose_target_player` must be
       structural there (executor.c:52) or the engine never walks its
       effect_steps, and no prompt of this shape is raised at all. */
    {
        /* or_card_types gate: record the chosen TYPE before the
           continuation runs, so the reveal/select that follow read it
           (look.rs::handle_or_card_types). */
        if (!was_skip && tck == RB_CTK_OR_CARD_TYPES &&
            selected_idx >= 0 && selected_idx < saved_pending.n_heart_options)
            rb_look_record_or_answer(g, saved_pending.heart_options[selected_idx]);
        int restore = (eff != NULL &&
                       (tck == RB_CTK_SELF_OR_OPPONENT ||
                        tck == RB_CTK_SELF_OR_OPPONENT_CAMEL));
        if (restore) rb_resolver_set_resume_eff(g, eff);
        /* A change_state optional gate (state.c; Rust change_state.rs:
           583 emit_pay_skip_gate with ChoiceRoute::ChangeState): option
           0 is the REFUSAL, option 1 accepts. Rust re-runs the saved
           change_state effect with optional_cost_result recorded, and a
           refusal is stopped by optional_cost_skip_gate
           (gates.rs:195-213), which drops the parked tail. The C parked
           no effect (def == NULL) and walked the conditional tail
           either way: a decline still moved the live card (and the
           「そうした場合」 consequence ran), while an accept never
           activated the member. */
        if (tck == RB_CTK_CHANGE_STATE_OPTIONAL) {
            int pay_gate = !was_skip && selected_idx != 0;
            int cur0 = g->queue.cur;
            if (cur0 >= 0 && cur0 < RB_QUEUE_DEPTH)
                g->queue.entries[cur0].optional_cost_result = pay_gate ? 1 : 0;
            /* No entry on the inline path: the queue latch is its
               carrier, consumed by the gate in state.c. */
            g->queue.last_optional_cost_result = pay_gate ? 1 : 2;
            if (!pay_gate) {
                /* optional_cost_skip_gate: the resolution stops here. */
                rb_queue_take_pending_actions(g);
                g->queue.last_optional_cost_result = 0;  /* consumed: do not leak into a later gate */
                rb_resolver_clear_choice_state_and_resume(&self);
                c->resume_tail = 1;
                return;
            }
            /* Accepted: run the change_state step that raised the gate
               again -- it reads optional_cost_result and now takes the
               effect branch instead of re-raising the gate. */
            {
                int step = -1;
                if (cont)
                    for (int j = cont_from - 1; j >= 0 && j < cont->n_child; j--)
                        if (cont->child[j] && rb_effect_action_str(cont->child[j]) &&
                            !strcmp(rb_effect_action_str(cont->child[j]), "change_state")) {
                            step = j; break;
                        }
                if (step >= 0)
                    rb_execute_effect_ex(g, entry_actor, cont->child[step], host);
            }
            if (!rb_has_pending_choice(g))
                rb_resolver_continue_siblings(g, entry_actor, host, cont, cont_from);
            return;
        }
        /* Rust dispatches (SelectTarget, Skip) to handle_general_skip
           -- result_handlers.rs:205-227 -- and NEVER to handle_select_
           target. An empty SelectTarget answer IS a Skip
           (turn/actions/mod.rs:1157-1214), so calling the handler here
           re-raised the position prompt the player had just declined
           (parity_jidou leaves_stage declined position change:
           [RESUME_ANY] kind=2 target=position|destination idx=-1, then
           a NEW pending choice).
           Scoped to the POSITION prompt: a blanket guard regressed
           parity_under_member's optional-payment gate, whose decline
           arm lives in rb_resolver_handle_select_target (the skip of
           an optional COST is not Rust's handle_general_skip shape --
           it goes through the pay/skip handlers). */
        int is_position_prompt = (tck == RB_CTK_POSITION_DESTINATION ||
                                  tck == RB_CTK_POSITION);
        if (!was_skip || !is_position_prompt) {
            /* The position handler maps the answer through the prompt's
               ordered candidate list (filtered_indices), which the
               generic resume cleared above; hand the saved prompt back
               for the duration of the dispatch. Rust still has the
               choice in hand when its handler runs (choice.rs:306-323). */
            if (is_position_prompt && !was_skip) {
                g->queue.pending = saved_pending;
                g->queue.has_pending = 1;
            }
            rb_resolver_handle_select_target(&self, g, saved_pending.target[0] ? saved_pending.target : NULL, selected);
        }
        /* Take back ONLY the pointer this block re-parked: the
           continuation above can raise a NEW prompt that owns its own
           resume_eff (measured: Kasumi live-start look-then-discard set
           eff in the move step, this line nulled it, and the looked_at
           answer then ran with eff=NULL -- the card went to hand
           instead of the waitroom). A new context must survive. */
        if (restore && rb_resolver_resume_eff(g) == eff) rb_resolver_set_resume_eff(g, NULL);
    }
    /* Inline activation: the pay/skip answer above can raise the COST's
       own target prompt (a wait-cost member selection). The deferred
       effect parked with the gate must survive that second round trip;
       the stage-intent arm (rb_resolver_handle_stage_selection) runs it
       once the cost is settled. Without this re-park the effect was
       dropped: parity_state_per_card D (鬼塚夏美) never waited the
       opponent. Rust keeps it in the resolver across the prompt
       (resolver.rs:1615-1617 returns with awaiting.choice set). */
    if (rb_has_pending_choice(g) && def) rb_resolver_set_deferred_eff(g, def);
    /* gates.rs:195-213 `optional_cost_skip_gate` is a POST_COST gate:
       when the optional cost was DECLINED the resolution stops before
       the ability's effect. The pay/skip prompt's own option order is
       [skip, pay] (cost/handlers.rs handle_optional_cost_payment reads
       the answer as a boolean), so index 0 (or a real Skip) is the
       refusal. Without this test the parked effect ran anyway --
       measured on D12: the 2E gate was answered 0 and 宮下愛's deploy
       effect still executed, taking a hand member to stage. */
    int pay_skip_prompt = saved_pending.target[0] &&
        (strstr(saved_pending.target, "pay_optional") ||
         strstr(saved_pending.target, "skip_optional"));
    int gate_declined = pay_skip_prompt && (was_skip || selected_idx == 0);
    if (!was_skip && !gate_declined && def && !rb_has_pending_choice(g)) {
        /* Rust publishes `gs.activating_card` for the WHOLE resolution
           (resolver.rs:1317); the C restores it when the activation
           frame unwinds, so this deferred run read the stale 0. The
           baton-touch arm's cost comparison reads it
           (condition.c:2816) and its guard is `act >= 0`, so 0 passed
           as a REAL id: PL!HS-bp2-009-P compared the replaced member's
           cost against card 0 and the gate failed. Restore the host for
           the run, put it back afterwards (same rule as the
           continuation walk, choice.c:6485-6492). */
        int saved_act = g->activating_card;
        if (host >= 0) g->activating_card = host;
        int dat = rb_effect_action_type(def);
        if (rb_effect_action_str(def) && (dat == RB_ACTION_PAY_ENERGY ||
                            dat == RB_ACTION_ACTIVATION_COST))
            rb_pay_cost(g, actor, def);
        else
            rb_execute_effect_ex(g, actor, def, host);
        g->activating_card = saved_act;
    }
    /* Same general-skip discard as the SelectCard arm above (kept to
       the skippable shape: an optional COST's skip is handled by the
       pay/skip arms and must not discard its parked work). */
    if (was_skip && saved_pending.allow_skip)
        rb_queue_take_pending_actions(g);
    if (!rb_has_pending_choice(g))
        /* Rust executes resumed effects in the RESOLVER's context, i.e.
           the ability OWNER (entry player), not the seat that had to
           answer the prompt. `actor` here is the prompt's Choice.actor (the
           answering seat); rb_queue_pause_for_choice copies it from the
           emitter. A P2-owned ability answered on P1's turn therefore ran
           its tail as P1 (measured M1: a P2-owned 吟子's change_state
           scanned P2's own stage instead of P1's). */
        rb_resolver_continue_siblings(g, entry_actor, host, cont, cont_from);
#undef saved_pending
#undef self
}

/* R4c-3: typed SelectHeartColor answer handler. */
static void choice_answer_heart_color(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* record the picked heart color via the handler, then run the deferred
        gain_resource that consumes it. */
    rb_resolver_handle_heart_color_selection(&self, g, selected);
    if (!was_skip && def) {
        int dat = rb_effect_action_type(def);
        if (rb_effect_action_str(def) && (dat == RB_ACTION_PAY_ENERGY ||
                            dat == RB_ACTION_ACTIVATION_COST))
            rb_pay_cost(g, actor, def);
        else
            rb_execute_effect_ex(g, actor, def, host);
    }
    rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
#undef self
}

/* R4c-3: typed SelectPosition answer handler. */
static void choice_answer_position(RbAnswerCtx *c)
{
    GameState *g = c->g;
    const RbChoice *saved_pending = c->saved_pending;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    int actor = c->actor;
    int host = c->host;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* The same handler as the mode==1 park above — one twin, one place.
       The old body read the parked seat/zone/state off
       `rb_resolver_resume_eff(g)`, which the position producer never sets (and
       which the prompt's own answer path may already have freed), and it
       handed the ANSWER INDEX to the handler as the position NAME, so
       rb_stage_position_index("0") was -1 and the card fell to hand. */
    if (!was_skip)
        choice_apply_move_cards_position(g, actor, host, saved_pending,
                                         selected_idx, cont, cont_from);
}

/* R4c-3: typed SelectAutoAbility answer handler. */
static void choice_answer_auto_ability(RbAnswerCtx *c)
{
    GameState *g = c->g;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    rb_resolver_handle_auto_ability_selection(g, was_skip ? -1 : selected_idx);
}

/* R4c-3: default answer handler (no typed variant matched). */
static void choice_answer_default(RbAnswerCtx *c)
{
    GameState *g = c->g;
    int was_skip = c->was_skip;
    int is_cost = c->is_cost;
    int actor = c->actor;
    int host = c->host;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    if (!was_skip && def) {
        if (is_cost) rb_pay_cost(g, actor, def);
        else         rb_execute_effect_ex(g, actor, def, host);
    }
    rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
}

/* R4c-4: per-answer resume context + typed mode handlers. The former inline
   `mode` ladder of rb_resume_with_choice_indices_impl lived in one 1,140-line
   function; each producer's pending-choice route is now a named handler so the
   orchestrator reads as a linear flow (preamble -> clear -> mode -> generic). */
#define RB_RESUME_FALLTHROUGH (-99)
typedef struct RbResumeCtx {
    GameState *g;
    RbAbilityResolver *self;
    const RbChoice *saved_pending;
    const int *selected_indices;
    int n_indices;
    int selected_idx;
    int was_skip;
    int actor;
    int mode;
    int is_select;
    AbilityEffect *eff;
    int host;
    int replacement_actor;
    AbilityEffect *def;
    AbilityEffect *target_selection_eff;
    const AbilityEffect *cont;
    int cont_from;
    int kind;
    int entry_actor;
    int decline;
} RbResumeCtx;

/* R4c-4: mode 2 — look / select pool answer (look.c). */
static int choice_mode_look_pool(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int actor = c->actor;
    int is_select = c->is_select;
    int host = c->host;
    int entry_actor = c->entry_actor;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    const char *dest = eff ? rb_effect_dest_str(eff) : NULL;
    const char *remainder = eff ? rbe_remainder_destination_str(eff) : NULL;
    int has_discard_rem = eff && rbe_discard_remaining_has(eff);
    int discard_remaining = has_discard_rem
                                ? (rbe_discard_remaining_int(eff) != 0)
                                : -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, mapped_heap, RB_MAX_ZONE);
    if (!mapped_heap) return -1;
#define mapped mapped_heap
#else
    int mapped[RB_MAX_ZONE];
#endif
    int raw_ords[RB_MAX_ZONE];
    int n_mapped = 0;
    for (int i = 0; i < n_indices; i++) {
        int mapped_index = map_choice_index(&saved_pending, selected_indices[i]);
        if (mapped_index >= 0 && n_mapped < RB_MAX_ZONE) {
            raw_ords[n_mapped] = selected_indices[i];
            mapped[n_mapped++] = mapped_index;
        }
    }
    int look_owner = rb_resolver_look_owner(g);
    if (look_owner < 0 || look_owner > 1) look_owner = actor;
    int sel_before_arm = g->n_selected_cards;
    /* The MOVER's take prompt has its own continuation shape: record the
       picks, take exactly those out of the pool and place them. The generic
       look finalize below is the look_and_select one (see
       rb_look_resume_move_answer). `eff` was captured before the pending
       choice was cleared, so its action is still readable here. */
    extern int rb_look_take_answer_rejected(GameState *g);
    if (eff && rb_effect_action_str(eff) && rb_effect_action_type(eff) == RB_ACTION_MOVE_CARDS)
        rb_look_resume_move_answer(g, look_owner, mapped, n_mapped);
    else {
        rb_look_resume_indices(g, look_owner, mapped, n_mapped,
                               dest, remainder, discard_remaining, is_select);
        if (is_select && !strcmp(saved_pending.zone, "deck") &&
            g->n_selected_cards > sel_before_arm) {
            rb_resolver_record_deck_chosen_names(g, &saved_pending,
                                                 raw_ords, mapped, n_mapped,
                                                 sel_before_arm);
        }
    }
    if (rb_look_take_answer_rejected(g)) {
        /* move/mod.rs:3070-3090 -- the per-group over-pick is an Err out of
           resume_with_choice: the ability terminates and no continuation
           runs. Report it with the C's negative return. */
        rb_resolver_set_resume_eff(g, NULL);
        g->queue.state = RB_QUEUE_IDLE;
        return -1;
    }
    /* Rust result_handlers.rs:41-65 / select_card.rs:651-664: a skippable
       SelectCard answered with nothing is a decline -- handle_general_skip
       TAKEs and DROPS entry.pending_actions, then clears choice state and
       resumes with an EMPTY continuation. In the old dual-runner C this arm
       was harmless because save_remaining marked the owned tail `ran=1`;
       once the single pending_actions runner made those clones live, this
       arm re-ran the entire tail after a decline (live_start_skip_topdeck_
       grants_no_hearts, niko paying-the-offer, declined topdeck blade). */
    int skip_drops_tail = c->was_skip && choice_empty_select_cards_drops_tail(&saved_pending);
    if (skip_drops_tail)
        rb_queue_take_pending_actions(g);
    AbilityEffect *after_look = rb_resolver_after_look(g);
    rb_resolver_set_after_look(g, NULL);
    if (after_look && !rb_has_pending_choice(g) && !skip_drops_tail)
        rb_execute_effect_ex(g, actor, after_look, host);
    /* ONE consumer for the parked tail (choice/mod.rs:125-179): this arm
       ends the answer, so a batch parked by the next sequential step has no
       runner without this. Guarded to the OWNED batch only (the `cont`
       fallback double-ran in T1). When the answered select yielded
       NOTHING, a conditional sequential's later steps must not run --
       pass that verdict in. */
    if (!skip_drops_tail && !rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
        /* entry_actor (the ABILITY owner), not the answering seat: the
           parked tail belongs to the ability. With the opponent seated for
           Q118's second pick, `actor` is p2 and the following move
           took/placed for p2 (H1 "reaches the ACTIVATOR's hand" failed). */
        rb_resolver_continue_siblings_cf(g, entry_actor, host, cont, cont_from,
            (cont && cont->conditional_flag && g->n_selected_cards == sel_before_arm)
                ? 1 : -1);
#ifdef RB_PROFILE_TIGHT
#undef mapped
#endif
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 1 — position answer (stage swap / deck placement / position change). */
static int choice_mode_position(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    int actor = c->actor;
    int host = c->host;
    int replacement_actor = c->replacement_actor;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    int kind = c->kind;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* mode==1 is the C's standing slot for "a position answer", and it is
       shared by two DIFFERENT Rust contexts: Rule 4.5.5's stage swap
       (state.c:1498 opens a SelectTarget, state.c:1507 resumes it) and
       MoveCardsPosition's placement (move.c:1813, a SelectPosition). Only
       the first is the stage-swap twin. rb_resume_position_change early-
       returns on `src < 0` because the arriving card is not on stage yet,
       so every placement answer was a silent no-op: the card had already
       been taken out of its source zone and was never placed anywhere.
       Rust's key is the Choice kind (result_handlers.rs:233-238), so the
       kind decides here too. */
    if (saved_pending.is_deck_placement) {
        /* position.rs:428-528 -- a multi-card top/bottom placement is ONE
           prompt carrying the whole batch; every card goes to the SAME end
           and the named order reads in order at BOTH ends (deck_top inserts
           in reverse, deck_bottom appends forward). The batch rides the
           prompt's filtered_indices (move.c fills it), because the C Choice
           has no list field of its own. The cards are still in their source
           zone -- position.rs:469-527 removes each one as it places it. */
        int seat = (replacement_actor >= 0) ? replacement_actor : actor;
        if (seat < 0 || seat > 1) seat = 0;
        const char *src = rb_resolver_draw_source(g)[0]
                              ? rb_resolver_draw_source(g) : "hand";
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, batch_heap, RB_MAX_ZONE);
        if (!batch_heap) return -1;
#define batch batch_heap
#else
        int batch[RB_MAX_ZONE];
#endif
        int nb = 0;
        for (int i = 0; i < saved_pending.n_filtered_indices && nb < RB_MAX_ZONE; i++)
            batch[nb++] = saved_pending.filtered_indices[i];
        if (nb == 0 && host >= 0) batch[nb++] = host;
        RbPlayer *PP = &g->p[seat];
        RbBag *deck = &PP->deck;
        if (!was_skip) {
            int bottom = (selected_idx != 0);
            for (int k = 0; k < nb && deck->n < RB_MAX_ZONE; k++) {
                int cid = bottom ? batch[k] : batch[nb - 1 - k];
                if (cid < 0) continue;
                if (!strcmp(src, "hand")) {
                    for (int h = 0; h < PP->hand.n; h++)
                        if (PP->hand.cards[h] == cid) {
                            rb_hand_remove_card(PP, h); break;
                        }
                } else if (!strcmp(src, "discard") || !strcmp(src, "waitroom")) {
                    int w = 0;
                    for (int h = 0; h < PP->discard.n; h++)
                        if (PP->discard.cards[h] != cid)
                            PP->discard.cards[w++] = PP->discard.cards[h];
                    PP->discard.n = w;
                }
                if (bottom) {
                    deck->cards[deck->n++] = cid;
                } else {
                    for (int q = deck->n; q > 0; q--)
                        deck->cards[q] = deck->cards[q - 1];
                    deck->cards[0] = cid;
                    deck->n++;
                }
            }
        }
#ifdef RB_PROFILE_TIGHT
#undef batch
#endif
        /* position.rs:408-423 + :552-559: an OPTIONAL effect's use_limit is
           spent when the placement answer arrives ("skip" spends nothing).
           The gate is not re-derived: a key for a limit-less printed ability
           is never consulted (same argument as the answer tail's record,
           choice.c:7542-7550), and the entry flag makes the two records
           mutually exclusive. Without it 「ターン1回」 stayed re-activatable
           after a prompted placement (measured F3). */
        if (!was_skip && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
            if (ce->card_id >= 0 && ce->ability_idx >= 0 && !ce->use_limit_recorded) {
                rb_record_ability_use(g, ce->card_id, ce->ability_idx);
                ce->use_limit_recorded = 1;
            }
        }
    } else if (kind == RB_CHOICE_SELECT_POSITION) {
        if (!was_skip)
            choice_apply_move_cards_position(g, actor, host, &saved_pending,
                                             selected_idx, cont, cont_from);
    } else if (!was_skip && eff) {
        rb_resolver_set_active(g, 1);
        rb_resolver_set_choice_result(g, selected_idx);
        rb_resume_position_change(g, actor, eff, host, selected_idx);
        rb_resolver_set_active(g, 0);
    }
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 3 — auto-ability deferred body. */
static int choice_mode_auto_ability(RbResumeCtx *c)
{
    if (!c->was_skip && c->def) rb_execute_effect_ex(c->g, c->actor, c->def, c->host);
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 4 — optional draw gate (draw.rs execute_draw_wrapper). */
static int choice_mode_draw_gate(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    int actor = c->actor;
    int host = c->host;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* DEFECT 1: the gate's verdict comes from the ANSWER SHAPE
       (choice_pay_skip_answer), never from `selected_idx < 0`. draw.c:524
       opens a SelectTarget with target "draw:skip" and
       allow_skip=1, i.e. a two-option yes/no question whose option 0 is the
       printed 「no」 — Rust's `selected == "0"` refusal
       (cost/handlers.rs:1373). Reading it through `was_skip` made every
       decline look like a payment and ran the draw.
       A prompt that is not a pay/skip gate keeps the old reading, so this
       arm cannot change the meaning of any other mode-4 producer. */
    int gate = choice_pay_skip_answer(&saved_pending, selected_idx);
    int paid = (gate < 0) ? !was_skip : (gate == 1);
    int declined = (gate == 0);
    if (paid && eff) {
        /* Re-execute the full draw effect with optional stripped
           (mirrors Rust compound.rs:514 set_optional(None)): effect-level
           routing (distinct dedupe, card_type filter, destination) is
           preserved instead of the reduced low-level draw. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, eff_copy_heap, eff);
        if (!eff_copy_heap) return 0;
#define eff_copy (*eff_copy_heap)
#else
        AbilityEffect eff_copy = *eff;
#endif
        eff_copy.is_optional = 0;
        rb_effect_draw_card(g, actor, &eff_copy, host);
        /* The pause parked the optional draw itself (optional stripped) as
           a remaining action, and Rust's answer handler only records the
           verdict -- the resumed pending list is what draws. Drop the
           matching parked clone so the continuation cannot draw a SECOND
           time (measured: parity_realcard_walkthrough D2, deck -2 / hand
           +2 for one paid draw). A ran-flag mark does not work here: the
           owned-batch consumer resets the flags as it takes the batch. */
        rb_queue_drop_pending_action_like(g, &eff_copy);
#ifdef RB_PROFILE_TIGHT
#undef eff_copy
#endif
    } else if (paid) {
        int n = 0;
        int t = rb_resolver_draw_target(g);
        int self_id = rb_resolver_draw_self_id(g);
        if (t == 2) { /* both */
            n += rb_draw_cards_for_player(g, &g->p[0], 0, (uint8_t)rb_resolver_draw_count(g),
                    rb_resolver_draw_source(g), rb_resolver_draw_dest(g),
                    rb_resolver_draw_ctype(g), 0, NULL, NULL, -1);
            n += rb_draw_cards_for_player(g, &g->p[1], 1, (uint8_t)rb_resolver_draw_count(g),
                    rb_resolver_draw_source(g), rb_resolver_draw_dest(g),
                    rb_resolver_draw_ctype(g), 0, NULL, NULL, -1);
        } else {
            n += rb_draw_cards_for_player(g, &g->p[t], t, (uint8_t)rb_resolver_draw_count(g),
                    rb_resolver_draw_source(g), rb_resolver_draw_dest(g),
                    rb_resolver_draw_ctype(g), 0, NULL, NULL, self_id);
        }
        g->last_draw_count = n;
    }
    /* DEFECT 3: a DECLINED optional cost ends the whole ability, it does
       not merely skip one step. Rust runs the POST_COST_GATES right after
       pay_ability_cost (resolver.rs:1182 then :1193-1199) and
       optional_cost_skip_gate (gates.rs:195-213, registered at gates.rs:258)
       stops on `optional_cost_result == Some(false)`, so
       run_ability_effect (engine.rs:267-286) is never reached and the
       ability's remaining commands are never resumed.

       Ordering matters and is preserved here: the decline is recorded and
       the parked commands dropped BEFORE anything else runs, exactly as
       handlers.rs:1373-1392 records the refusal before calling
       resume_pending_actions. That is what keeps a later, NON-cost skip
       from being corrupted — a prompt that is not a pay/skip gate never
       reaches this arm, so its continuation is left exactly as it was. */
    if (declined) choice_record_pay_skip_decline(g);
    /* Continue the parent ability's remaining steps through the ONE consumer
       Rust has for the parked tail (choice.rs:108-126). This arm used to
       re-implement the `cont` walk inline, which ignored the entry's owned
       clones entirely — the same two-sources defect rb_resolver_continue_
       siblings now guards. A decline is the exception: the tail is dropped,
       not replayed. */
    if (!declined) rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 5 — C6 keep-shuffle-under answer. Mirrors Rust
   choice/select_card.rs:316-445: mapped hand positions (ctx.mfi) are recorded
   in keep_shuffle_selected, partial selections re-prompt, and
   rb_keep_shuffle_answer advances phase 1 -> opponent phase 2 -> both-draw. */
static int choice_mode_keep_shuffle(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int pl = (c->actor == 0 || c->actor == 1) ? c->actor
                                              : choice_pending_seat(g, g->active);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, mapped, RB_MAX_ZONE);
    if (!mapped) return RB_RESUME_FALLTHROUGH;
#else
    int mapped[RB_MAX_ZONE];
#endif
    int nm = 0;
    if (!c->was_skip) {
        for (int i = 0; i < n_indices && nm < RB_MAX_ZONE; i++) {
            int mi = map_choice_index(&saved_pending, selected_indices[i]);
            if (mi >= 0) mapped[nm++] = mi;
        }
    }
    rb_keep_shuffle_answer(g, pl, mapped, nm);
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 6 post-clear — mover took cards out of the looked-at pool. */
static int choice_mode_continue_siblings(RbResumeCtx *c)
{
    rb_resolver_continue_siblings(c->g, c->actor, c->host, c->cont, c->cont_from);
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-5: generic answer route (mode 0 or any producer that did not stamp a
   pending-choice resume_route) — routes by choice kind to the typed RbAnswerCtx handlers,
   mirroring Rust provide_choice_result's match. Each handler applies the
   selection's mutation, then clears state and resumes the queue.
   Returns RB_RESUME_FALLTHROUGH to continue into the resume tail, or the
   value to return from rb_resume_with_choice_indices_impl verbatim. */
static int choice_answer_generic(RbResumeCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int selected_idx = c->selected_idx;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    int kind = c->kind;
    int decline = c->decline;
    AbilityEffect *eff = c->eff;
    AbilityEffect *def = c->def;
    AbilityEffect *target_selection_eff = c->target_selection_eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    char selbuf[32];
    const char *selected = NULL;
    if (!was_skip) { snprintf(selbuf, sizeof(selbuf), "%d", selected_idx); selected = selbuf; }
    /* The full answer, mapped through the choice's filtered_indices exactly
       like the mode==2 (select) arm above and like Rust's ctx.mfi. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, sel_multi_heap, RB_MAX_ZONE);
    if (!sel_multi_heap) return -1;
#define sel_multi sel_multi_heap
#else
    int sel_multi[RB_MAX_ZONE];
#endif
    int n_sel_multi = 0;
    for (int i = 0; i < n_indices; i++) {
        int mi = (selected_indices && selected_indices[i] >= 0)
                    ? map_choice_index(&saved_pending, selected_indices[i]) : -1;
        if (mi >= 0 && n_sel_multi < RB_MAX_ZONE) sel_multi[n_sel_multi++] = mi;
    }
    int def_at = rb_effect_action_type(def);
    int is_cost = (def && rb_effect_action_str(def) &&
                   (def_at == RB_ACTION_PAY_ENERGY ||
                    def_at == RB_ACTION_ACTIVATION_COST));
    /* Faithful port of Rust dispatch_choice_result
       (engine/src/ability/choice/result_handlers.rs:204-226):
         (SelectCard{count:0, allow_skip:true}, Skip) => handle_any_number_skip
         (SelectCard{..} | SelectTarget{..}, Skip)       => handle_general_skip
         (SelectCard{..}, CardSelected{..})              => handle_select_card
       A Skip on a SelectCard therefore NEVER reaches handle_select_card /
       handle_discard_selection: handle_general_skip takes the pending
       actions, clears the choice state and resumes execution. Without the
       dedicated skip arms, a skip on a MANDATORY (allow_skip=false)
       discard-zone SelectCard re-entered handle_discard_selection, whose
       "an empty pick must re-offer" branch (choice.rs:2346-2371) rebuilt
       the same pending choice forever, so rb_resume_with_choice(state, -1)
       never converged.
       Rust's two SelectCard skip handlers both end in a resume of the
       resolver's EXECUTION CONTEXT: handle_general_skip is
       take_pending_actions -> clear_choice_state -> resume_execution
       (result_handlers.rs:79-87) and handle_any_number_skip is
       clear_choice_state_and_resume (result_handlers.rs:68-73). In Rust
       the ability's own effect lives on the ability_queue entry that is
       still current, so continuing the context runs it. In C the ability
       was never queued: engine.c:1089-1102 parks ab.effect in
       queue.deferred and then SKIPS the inline run precisely because a
       choice is pending, so queue.deferred IS the execution context and
       only this function can carry it forward. rb_resolver_clear_choice_
       state() reaches rb_clear_pending_choice() (choice.c:2418), which
       NULLs queue.deferred, which is why the continuation has to be run
       from the pointer captured before the clear — otherwise declining an
       optional SelectCard cost drops the ability's effect entirely. */
    if (decline && kind == RB_CHOICE_SELECT_CARD &&
        !(saved_pending.count == 0 && saved_pending.allow_skip)) {
        /* Rust stage_discard.rs:214-225 -- a skip of the combined-pool
           target="both" self-half prompt drops ONLY pending[0] (the self
           re-apply); the queued opponent half behind it must still run.
           Handle it before the generic decline gate below, which takes the
           whole pending batch. */
        if (rb_resolver_both_activation_pending_self(g)) {
            /* Rust stage_discard.rs:214-225 drops pending[0] (the self
               re-apply) so the queued opponent half still runs. In C the
               self re-apply lives in the resolver's deferred_eff, NOT in
               pending_actions[0] -- pending[0] IS the opponent half parked
               by rb_misc_handle_both_targets. Clearing choice state here
               (without running the skipped `def` continuation) suppresses
               the self re-apply and leaves pending[0] for the tail drain. */
            rb_resolver_set_both_activation_pending_self(g, 0);
            rb_resolver_clear_choice_state_and_resume(&self);
            return RB_RESUME_FALLTHROUGH;
        }
        /* gates.rs:195-213 `optional_cost_skip_gate` — a POST_COST_GATE
           (gates.rs:258) that STOPS resolution with `effect_started = true`
           the moment `entry.optional_cost_result == Some(false)`, so
           run_ability_effect (engine.rs:267-286) never runs. A skip on a
           cost SelectCard is exactly that refusal, so the parked
           continuation must not be carried forward: this is the C
           counterpart of the engine.c fix that latched the skip. */
        int stop = choice_declined_cost_stop(g, &saved_pending);
        /* Was the answered prompt a COST prompt? Only then is `def` the
           ability's not-yet-started effect that must be carried forward.
           A skip of an effect-phase prompt is Rust's handle_general_skip:
           take_pending_actions -> clear -> resume (result_handlers.rs:93-101),
           and the effect (which parked itself as a pending action, e.g.
           ability_ops.rs:755 set_pending_actions(vec![effect])) is DROPPED,
           never re-applied. Re-applying it re-ran the effect with an empty
           selection and answered its own re-prompt with option 0
           (measured: F_skip invalidated the target it had declined). */
        char cost_act[48];
        int cost_prompt = rb_queue_cost_action_for_choice(
            g, &saved_pending, cost_act, sizeof cost_act, NULL);
        if (rb_debug_enabled("RB_MOVE_DEBUG")) {
            int ci = g->queue.cur;
            RB_DEBUG_LOG( "[COST_SKIP] def=%p action=%s stop=%d cost_prompt=%d cur=%d cid=%d eff_started=%d opt_res=%d pend_act=%d\n",
                    (void *)def, (def && rb_effect_action_str(def)) ? rb_effect_action_str(def) : "-", stop,
                    cost_prompt, ci,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].card_id : -99,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].effect_started : -99,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].optional_cost_result : -99,
                    rb_queue_has_pending_actions(g));
        }
        /* select_card.rs:651-665 — on an allow_skip hand selection with empty
           indices, Rust sets entry.optional_cost_result = Some(false) and
           drops pending_actions ONLY for non-opponent actions. An opponent
           action (e.g. 「相手は手札を1枚控え室に置いてもよい」 declined) KEEPS
           pending_actions so the sibling conditional_on_optional runs via
           resume_pending_actions with optional_cost_result == Some(false)
           (routing to its penalty / conditional branch). Previously this
           arm dropped the owned tail unconditionally and relied on the
           raw AST `cont` walk to re-run it. */
        /* Rust select_card.rs:651 is inside handle_hand_selection, reached
           ONLY from ZoneId::Hand (select_card.rs:116-119). A stage/waitroom
           prompt with target_player_id="opponent" (e.g. Niko's 「相手の
           メンバーをアクティブにする」 pay-offer) is NOT an opponent action
           in that sense: declining its member pick must drop the tail
           (draw_card) just like any other skippable SelectCard. */
        int is_opp_act = saved_pending.zone[0] &&
                         !strcmp(saved_pending.zone, "hand") &&
                         choice_target_kind(saved_pending.target_player_id) == RB_CTK_OPPONENT;
        if (saved_pending.allow_skip && !cost_prompt) {
            int oi = (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
                         ? g->queue.choice_entry : g->queue.cur;
            if (oi >= 0 && oi < g->queue.n_entries)
                g->queue.entries[oi].optional_cost_result = 0;
        }
        int took = 0;
        if (!is_opp_act)
            took = rb_queue_take_pending_actions(g);
        rb_resolver_clear_choice_state(&self);
        if (is_opp_act) {
            if (!rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
                rb_resolver_continue_siblings(g, actor, host, NULL, 0);
        } else if (!stop && took == 0) {
            choice_run_skipped_continuation(g, def, is_cost, actor, host, cont, cont_from,
                                            cost_prompt || rb_resolver_moved_count(g) > 0);
        }
        rb_resolver_resume_execution(&self);
        return RB_RESUME_FALLTHROUGH;
    }
    if (decline && kind == RB_CHOICE_SELECT_CARD) {
        /* handle_any_number_skip (result_handlers.rs:67-72) */
        int stop_dbg = choice_declined_cost_stop(g, &saved_pending);
        RB_DEBUG_LOG( "[ANY_SKIP] def=%p is_cost=%d cont=%p cont_from=%d stop=%d pend_act=%d\n",
                (void *)def, is_cost, (void *)cont, cont_from, stop_dbg,
                rb_queue_has_pending_actions(g));
        /* result_handlers.rs:67-73 handle_any_number_skip ->
           clear_choice_state_and_resume (choice/mod.rs:504-507): clear
           choice state FIRST, then resume_pending_actions. In C's inline
           debut path the deferred `def` IS that pending tail; running it
           before clear_choice_state let rb_clear_pending_choice wipe the
           freshly emitted follow-up prompt (kanan_bp5_003_debut_discard_
           recover_aqours_lives: expected PD SelectCard:1 / PF 0,1, got
           PD none). */
        publish_selected_cards(&self);
        rb_resolver_clear_choice_state(&self);
        if (!stop_dbg)
            choice_run_skipped_continuation(g, def, is_cost, actor, host, cont, cont_from, 1);
        rb_drain_ability_queue(g);
        return RB_RESUME_FALLTHROUGH;
    }
    /* W2 (-Waddress). "discard your entire hand" optional cost.
       Rust: `Some(SelectTargetKind::PayCostAllDiscard) =>
       self.handle_pay_cost_all_discard(gs, selected)` (choice.rs:2816-2818),
       reached through `SelectTargetKind::from_str` (enums.rs:688-708), whose
       PayCostAllDiscard arm is the EXACT literal "pay_cost_all:discard_all"
       (enums.rs:705) -- an equality match, not a substring search.

       The old line had FOUR defects, all of which had to be fixed together
       or the guard stays dead:

         1. `g->queue.pending.target` is `char target[64]` (rabuka.h:943), so
            it decays to `char *` and the `&&` could NEVER be false. It was
            a null check written where a presence check was meant. The rest of
            this file already uses the correct idiom
            (`pending.target[0] ? ... : ...` at :991/:1983/:2160/:3227/:3725/
            :4768/:5216); this line was the outlier.
         2. The literal was "pay_cost_all_discard" -- UNDERSCORE. Every
            producer and table in this tree spells it "pay_cost_all:
            discard_all" (enums.c:386/:407, misc.c:2075,
            tests/test_parity_enums.c:278). `strstr` can therefore never
            match, so the branch was unreachable even with a correct
            presence test.
         3. It used `strstr` where Rust uses an exact match, which would
            also have fired on a longer unrelated target string.
         4. FOUND WHEN LANDING, and the reason the corrected routing still
            did not fire: `rb_clear_pending_choice` (choice.c:4483) memsets
            the WHOLE `g->queue.pending`, and it runs at :4815 -- 274 lines
            ABOVE this guard. So `g->queue.pending.target` is not merely
            always-true-and-then-useless here, it is ALWAYS EMPTY at this
            point, and the corrected exact-match test could never match it
            either. Every other arm in this function that needs the prompt's
            own text reads `saved_pending`, the copy captured at :4761 before
            the clear (:4784 route, :4790 target, :5265/:5269 the
            SelectTarget dispatch itself). This guard now reads the same copy,
            which is what makes the correction observable rather than inert.

       `rb_select_target_kind_from_str` (enums.c:369-388) is the 16/16 exact
       twin of Rust's `SelectTargetKind::from_str`, so routing through it is
       Rust's own dispatch rather than a second hand-written table, and it
       returns -1 for NULL and for every unknown spelling.
       REACHABILITY: see the W-A2-paycostall row in tools/audit_w_gate.c --
       2 corpus nodes, PL!SP-bp7-011-P and PL!SP-bp7-011-R, ability #0 each
       (both 登場, cost `move_cards source=hand destination=discard all=true
       optional=true`). The prompt is raised and this arm is what answers it;
       the sibling guard in rb_resolver_handle_select_target is the second
       route and now matches on the same exact literal. */
    if (rb_select_target_kind_from_str(saved_pending.target)
            == RB_STK_PAY_COST_ALL_DISCARD) {
        rb_handle_pay_cost_all_discard(g, actor, selected);
        /* handlers.rs:2601-2631 -- after the cost is settled Rust runs the
           entry's effect (accepted, not started), else resumes the parked
           actions. The C entry-less path (inline activation, measured
           [DEBUT_COST_PENDING] cur=0 n=0) has neither an entry for
           rb_handle_pay_cost_all_discard to run from nor a parked tail in
           `cont`, so the gated draw was silently dropped: it must run the
           deferred effect directly, exactly like the mode-0 resume. */
        int accepted2 = selected && strcmp(selected, "skip_optional_cost") && strcmp(selected, "0");
        if (cont) rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
        else if (accepted2 && def && !rb_has_pending_choice(g) &&
                 !rb_queue_has_pending_actions(g))
            rb_execute_effect_ex(g, actor, def, host);
        return 1;
    }
    /* The `self`/`saved_pending` convenience macros would collide with
       RbAnswerCtx's own field names, so drop them before building the ctx. */
#undef self
#undef saved_pending
    RbAnswerCtx actx;
    memset(&actx, 0, sizeof(actx));
    actx.g = g;
    actx.self = self_p;
    actx.saved_pending = c->saved_pending;
    actx.selected_indices = selected_indices;
    actx.n_indices = n_indices;
    actx.selected_idx = selected_idx;
    actx.selected = selected;
    actx.was_skip = was_skip;
    actx.actor = actor;
    actx.host = host;
    actx.entry_actor = entry_actor;
    actx.eff = eff;
    actx.def = def;
    actx.target_selection_eff = target_selection_eff;
    actx.cont = cont;
    actx.cont_from = cont_from;
    actx.is_cost = is_cost;
    actx.sel_multi = sel_multi;
    actx.n_sel_multi = n_sel_multi;
    switch (kind) {
    case RB_CHOICE_SELECT_CARD:
        choice_answer_select_card(&actx);
        cont = actx.cont;
        break;
    case RB_CHOICE_SELECT_TARGET:
        choice_answer_select_target(&actx);
        if (actx.resume_tail) return RB_RESUME_FALLTHROUGH;
        break;
    case RB_CHOICE_SELECT_HEART_COLOR:
        choice_answer_heart_color(&actx);
        break;
    case RB_CHOICE_SELECT_POSITION:
        choice_answer_position(&actx);
        break;
    case RB_CHOICE_SELECT_AUTO_ABILITY:
        choice_answer_auto_ability(&actx);
        break;
    default:
        choice_answer_default(&actx);
        break;
    }
#ifdef RB_PROFILE_TIGHT
#undef sel_multi
#endif
    return RB_RESUME_FALLTHROUGH;
}

static int rb_resume_with_choice_indices_impl(GameState *g, const int *selected_indices,
                                                   int n_indices) {    if (!g || !g->queue.has_pending) return 0;
    int selected_idx = n_indices > 0 && selected_indices ? selected_indices[0] : -1;
    /* Rust can never hold current_index past the last entry while a choice is
       open: the prompt belongs to an entry that is not completed yet. The C can
       (measured h5, parity_target_player: cur=1 n=1 at answer time, so
       rb_entry_cost() was NULL and the accepted 2E gate charged nothing).
       Re-seat the index on the last entry before the answer is dispatched --
       the same entry the prompt was raised from. */
    if (g->queue.n_entries > 0 && g->queue.cur >= g->queue.n_entries) {
        RB_DEBUG_LOG( "[RESUME_CUR_CLAMP] cur=%d n=%d -> %d\n",
                g->queue.cur, g->queue.n_entries, g->queue.n_entries - 1);
        g->queue.cur = g->queue.n_entries - 1;
    }
    RB_DEBUG_LOG( "[RESUME_ANY] kind=%d zone=%s target=%s route=%d mode=%d idx=%d\n",
            g->queue.pending.kind, g->queue.pending.zone, g->queue.pending.target, g->queue.pending.route, g->queue.pending.resume_route, selected_idx);
    int actor = (g->queue.pending.actor == 0 || g->queue.pending.actor == 1)
                    ? g->queue.pending.actor
                    : choice_master_seat(g, g->active);
    RbResumeRoute mode = g->queue.pending.resume_route;
    int is_select = rb_resolver_is_select(g);
    AbilityEffect *eff = rb_resolver_resume_eff(g);
    int host = rb_resolver_resume_host(g);
    int replacement_actor = rb_resolver_actor(g);
    /* Capture the deferred effect BEFORE clearing the queue (clearing nulls it). */
    AbilityEffect *def = rb_resolver_deferred_eff(g);
    AbilityEffect *target_selection_eff = rb_resolver_target_selection_eff(g);
    RB_DEBUG_LOG( "[RESUME_CAPTURE] def=%p target=%p eff=%p host=%d rmode=%d cur=%d n=%d state=%d pending=%d\n",
            (void *)def, (void *)target_selection_eff, (void *)eff, host, mode,
            g->queue.cur, g->queue.n_entries, g->queue.state, g->queue.has_pending);
    const AbilityEffect *cont = NULL; /* raw resume_parent slot deleted */
    int cont_from = 0;
    int was_skip = (selected_idx < 0);
    if (was_skip && g->queue.pending.actor == 1)
        g->opponent_choice_declined = 1;
    int kind = g->queue.pending.kind;   /* captured BEFORE rb_clear_pending_choice */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_COPY(RbChoice, saved_pending_heap, &g->queue.pending);
    if (!saved_pending_heap) return 0;
#define saved_pending (*saved_pending_heap)
#else
    RbChoice saved_pending = g->queue.pending;
#endif
    /* Play-time cost reduction / alternative cost prompts (turn/actions/mod.rs:
       1099-1205): the Yes/No SelectTarget and the WaitStage payment SelectCard
       are owned by the paused play, not by an ability entry. Route them to the
       play-time resume handlers before the normal clear/dispatch. */
    if (kind == RB_CHOICE_SELECT_TARGET &&
        choice_target_kind(saved_pending.target) == RB_CTK_PLAY_TIME_COST_REDUCTION) {
        return rb_ptc_answer_target(g, selected_idx);
    }
    if (kind == RB_CHOICE_SELECT_CARD && g->ptc_active && g->ptc_accepted == 1) {
        return rb_ptc_answer_select_card(g, selected_indices, n_indices);
    }
    /* An EMPTY ANSWER is not a DECLINE, and Rust tells them apart by the PROMPT,
       not by the index. build_choice_result (turn/actions/mod.rs:1078-1087) turns
       EVERY SelectCard answer into `CardSelected { indices }` — an answer naming
       no card is `CardSelected([])`, never `Skip` — and dispatch_choice_result
       (result_handlers.rs:205-227) only routes `Skip` to handle_general_skip /
       handle_any_number_skip. So a MANDATORY SelectCard answered with zero picks
       must reach handle_select_card and pay its zero-card cost instead of
       `choice_declined_cost_stop` halting the resolution (k4: 「コストなしのライブ
       なら取得できる」 in parity_cce_gaps). profile_choice_is_skip
       (turn/actions/mod.rs:755-760) confirms the rule: for a SelectCard the only
       decline marker is card_id == Some(-1), while an empty index list is a
       selection. `allow_skip` is what decides it (mod.rs:807-812): a skippable
       prompt's empty answer IS a decline, a mandatory prompt's is not.
       Every other reader below keeps the original `was_skip` spelling, because
       Rust also reads an empty answer as a decline for success_replacement
       (turn/actions/mod.rs:922-947) and for SelectTarget
       (turn/actions/mod.rs:1157-1214); only the two dispatch arms of
       dispatch_choice_result are the ones `CardSelected([])` must NOT reach. */
    /* Rule 9.6.3.1: for a mandatory prompt an empty answer is not a refusal --
       the specified number is still owed -- so only a skippable SelectCard
       declines. */
    int decline = was_skip &&
                  !(kind == RB_CHOICE_SELECT_CARD &&
                    !choice_empty_select_cards_drops_tail(&saved_pending));
    /* Inline-path fallback latch for a following conditional_on_optional: a
       DECLINED optional hand SelectCard is the "did not happen" answer (0 on
       the entry). Set before the continuation runs so the conditional reads it. */
    if (decline && kind == RB_CHOICE_SELECT_CARD && saved_pending.allow_skip)
        g->queue.last_optional_cost_result = 2;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbAbilityResolver, self_heap);
    if (!self_heap) return 0;
#define self (*self_heap)
#else
    RbAbilityResolver self;
#endif
    memset(&self, 0, sizeof(self));
    self.gs = g; self.actor = actor; self.host_cid = host;
    {
        int n_ans = (selected_indices && n_indices > 0) ? n_indices : 0;
        if (n_ans > RB_MAX_CC_CARDS) n_ans = RB_MAX_CC_CARDS;
        for (int i = 0; i < n_ans; i++) self.answer_indices[i] = selected_indices[i];
        self.n_answer_indices = n_ans;
    }
    if (g->queue.pending.route == RB_ROUTE_CONDITIONAL_CHOICE) {
        self.pending_choice = g->queue.pending;
        self.has_pending_choice = 1;
        char choice_sel[32];
        choice_sel[0] = '\0';
        /* result_handlers.rs:68-101 -- dispatch_choice_result routes a SKIPPED
           answer to handle_any_number_skip / handle_general_skip, NEVER to
           handle_select_target. The empty string used to reach it and atoi("")
           is 0, so declining an optional choice executed its FIRST option
           (Kanon's followup debuted the card the test had skipped). "-1" is the
           existing no-option sentinel of that handler (:4757). */
        if (!was_skip) snprintf(choice_sel, sizeof(choice_sel), "%d", selected_idx);
        else snprintf(choice_sel, sizeof(choice_sel), "-1");
        rb_resolver_handle_select_target(&self, g, g->queue.pending.target[0] ?
                                        g->queue.pending.target : "choice", choice_sel);
        if (rb_has_pending_choice(g)) {
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
        } else {
            rb_resolver_set_resume_eff(g, NULL);
            g->queue.state = RB_QUEUE_IDLE;
            rb_drain_ability_queue(g);
            /* Rust completes the answered entry as the resolution finishes
               (queue.rs:812-830 `complete_current`), exactly like the tail at
               choice.c:6809-6835 below. This early route used to return with the
               entry started-but-uncompleted, so `cur` stayed on it and the NEXT
               ability's `ability_master_id()` resolved to THIS entry's player:
               measured on the wait-immunity tests, Katsuraki's target="both"
               split re-ran its self arm as the entry's p2 owner, so the
               opponent's wait was filtered as "own member" and the protected
               member was waited. */
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
                if (ce->effect_started && !ce->completed &&
                    !rb_queue_has_pending_actions(g)) {
                    rb_queue_complete_current(g);
                    rb_drain_ability_queue(g);
                }
            }
        }
        return 1;
    }
    rb_resolver_set_choice_result(g, selected_idx);   /* record the player's pick (select_number etc.) */
    /* Heart-color choice (draw.rs::execute_select_heart_color): map the picked
        option index back to a color so the following gain_resource consumes it. */
    if (g->queue.pending.kind == RB_CHOICE_SELECT_HEART_COLOR && !was_skip) {
        extern void rb_rules_set_conditional_choice(GameState *g, const char *value);
        if (selected_idx >= 0 && selected_idx < g->queue.pending.n_heart_options) {
            g->queue.selected_heart_color =
                (int)rb_parse_heart_color(g->queue.pending.heart_options[selected_idx]);
            /* target.rs:579-581: the answer is the entry's conditional_choice,
               which a following gain reads as single_fixed_heart first. */
            rb_rules_set_conditional_choice(g, g->queue.pending.heart_options[selected_idx]);
        }
    }
    if (mode == RB_RESUME_CONTINUE_SIBLINGS) {
        rb_move_handle_select_cards_looked_at(g, actor,
            was_skip ? NULL : &selected_idx, was_skip ? 0 : 1, NULL, -1);
        if (rb_has_pending_choice(g)) return 1;
    }
    rb_clear_pending_choice(g);
    if (rb_debug_enabled("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[POST_CLEAR] kind=%d mode=%d sel=%d route=%d\n",
                kind, mode, selected_idx, saved_pending.route);
    rb_resolver_set_resume_eff(g, NULL);
    g->queue.auto_ability = 0;
    g->queue.state = RB_QUEUE_RESOLVING;   /* resuming / draining an ability */
    /* The effect parked with the prompt belongs to the ENTRY's ability, and Rust
       re-runs it FROM THE ENTRY (`AbilityResolver::resume_pending_actions`,
       engine/src/ability/choice.rs:117-135, which calls
       `ability_queue.take_pending_actions()` — queue.rs:549-552 — then re-runs each
       parked action and stamps `entry.effect_started = true` when one re-opens a
       prompt, choice.rs:122-125).
       ⛔ CORRECTION 2026-10-04 (field census). This cited
       "`AbilityQueue::resume_pending_actions`, ability_queue.rs:522-536", and there
       is NO SUCH FUNCTION: `ability_queue.rs` no longer exists (the queue is
       engine/src/ability/queue.rs) and `resume_pending_actions` lives on the
       RESOLVER in choice.rs, not on the queue. `actor` above is
       the seat that has to ANSWER (rabuka.h, RbChoice.actor: "which player made the
       choice"), which is a different seat whenever the opponent is asked to pick —
       改札's 「ライブ成功時」 is exactly that shape: player 1's ability asks the
       OPPONENT to wait their members, so re-running the parked change_state with the
       answering seat resolved target="opponent" against the wrong board and the wait
       found no candidates at all (state.c's silent `nc == 0` return, state.c:317).
       Read the seat off the current entry, the way
       pca_adjusted_cost_after_modify does (game_state_abilities.c:2641). */
    int entry_actor = actor;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[g->queue.cur].player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            entry_actor = pid[1] - '1';
    } else {
        /* INLINE activation: no queue entry exists (measured: pid='?' n=0) and
           g->activating_card has already been restored to -1 by the time the
           continuation runs (measured: activating=-1). `host` is the card the
           prompt parked for (resume_host), so its OWNER is the seat the ability
           resolves for -- `actor` is only the seat that had to ANSWER, which
           for a target=opponent effect is the opponent, and the continuation
           re-entered change_state scanning the wrong stage (the chosen member
           was never waited). */
        int owner = host >= 0 ? rb_owner_of_card(g, host) : -1;
        if (owner >= 0 && owner <= 1) entry_actor = owner;
    }
    /* 「そうした場合」 gate: an EMPTY answer to a parent-conditional sequential's
       optional step drops the parked tail (choice.rs:307-321). Doing it here,
       once, keeps the tail out of BOTH routes that would otherwise replay it —
       the owned pending-action batch and the `cont` walk — so `cont` is retired
       for the rest of this resume instead of only clearing the batch.

       ⛔ CORRECTION 2026-10-05 (use-after-free fix fallout). The condition
       `!(was_skip && kind == RB_CHOICE_SELECT_CARD)` that used to guard this
       block was WRONG, and the justification it carried is cited to a file
       that does not exist: there is no `result_handlers.rs` in the tree (the
       dispatch is `dispatch_choice_result` in engine/src/ability/choice.rs).
       build_choice_result, turn/actions/mod.rs:1078-1087, is the line that
       decides it, and it is quoted verbatim in the note at :5043-5056 above:

           Choice::SelectCard { .. } => {
               let indices = card_indices.unwrap_or_else(...);
               Ok(ChoiceResult::CardSelected { indices })
           }

       EVERY SelectCard answer becomes `CardSelected { indices }` — an answer
       naming no card is `CardSelected([])`, NEVER `ChoiceResult::Skip`. So a
       declined optional SelectCard is still a `SelectCard` answer and DOES
       reach consume_deferred_gate (choice.rs:1048, inside handle_select_card,
       called before any cost routing). `indices.is_empty()` is the decline
       marker, not the RESULT VARIANT, and this C's `was_skip` is the same
       "no index" signal. Excluding the SelectCard kind therefore suppressed
       Rust's drop for exactly the shape Rust drops it for.

       MEASURED, and this is why it stayed hidden: the exclusion agreed with
       the observable answer only because the ability that raised the prompt
       had ALREADY been freed (game_state_abilities.c's pca_resolve_entry
       free-while-prompt-open, now fixed), so `cont` was a dangling pointer and
       `choice_deferred_conditional_gate`'s `cont->action` read was already
       undefined. With the lifetime fixed the stale exclusion became visible as
       two real regressions, both of which assert what Rust asserts:
         * parity_under_member kotori_live_start_skip_does_not_gain_heart —
           「手札にあるコスト2以下の『μ's』のメンバーカードを1枚公開し、この
           メンバーの下に置いてもよい。そうした場合、好きなハートの色を1つ
           指定する。…そのハートを1つ得る」 (cards/abilities.json:1626-1680,
           PL!-bp6-003-R＋ ab#0, a `sequential` whose first leg is
           `optional: true` and whose second leg is the heart colour + gain).
           The first leg's allow_skip prompt declined, the tail ran anyway, and
           a heart was named where Rust names none.
         * parity_cce_gaps h3_q158_skip_no_blade — the same 「そう場合」 shape,
           「そうした場合」 branch and blade obtained on a decline.

       The re-derived arm in choice_deferred_conditional_gate is already
       Rust-shaped: it fires only on an EMPTY answer (`n_indices > 0` returns 0),
       only on a prompt the optional step raised (`ch->allow_skip`), and only
       when the parked parent is a CONDITIONAL `sequential` (pause.rs:54). A
       mandatory SelectCard answered empty is therefore still excluded, which is
       the `decline` rule the same note derives at :5061-5062. Nothing else
       changes: no test is weakened and no other dispatch arm is touched. */
    if (choice_deferred_conditional_gate(g, &saved_pending, cont, n_indices)) {
        rb_queue_take_pending_actions(g);
        cont = NULL;
    }
    if (choice_target_kind(saved_pending.target) == RB_CTK_SUCCESS_REPLACEMENT) {
        int pl = (replacement_actor >= 0 && replacement_actor <= 1) ? replacement_actor : actor;
        int physical_index = map_choice_index(&saved_pending, selected_idx);
        /* turn/actions/mod.rs:894 -- `if let Some(replaced_card_id) =
         * game_state.pending_success_replacement_card_id.take()`. The `.take()`
         * is load-bearing: it LEAVES None behind, so a second read of the same
         * prompt cannot see the card again. Read from the DEDICATED field, not
         * from the shared `resume_host` (whose value is whatever the last resume
         * path left there). The `host` fallback can only be reached if some other
         * producer raised target="success_replacement" without stamping the slot,
         * which is not a shape this tree has; it keeps the pre-fix behaviour for
         * it rather than silently replacing card 0. */
        int replaced_card_id = g->pending_success_replacement_card_id;
        g->pending_success_replacement_card_id = -1;   /* Option::take() */
        if (replaced_card_id < 0) replaced_card_id = host;
        rb_handle_success_replacement_choice(g, pl, replaced_card_id, physical_index, !was_skip);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            rb_queue_complete_current(g);
        rb_resolver_set_resume_eff(g, NULL);
        rb_resolver_set_actor(g, -1);
        rb_resolver_set_resume_host(g, -1);
        rb_resolver_set_move_destination(g, NULL);
        rb_queue_set_state(&g->queue, RB_QUEUE_IDLE);
        rb_drain_ability_queue(g);
        return 1;
    }
    /* R4c-4: fill the per-answer resume context and route the mode ladder. */
    RbResumeCtx rctx;
    memset(&rctx, 0, sizeof(rctx));
    rctx.g = g;
    rctx.self = &self;
    rctx.saved_pending = &saved_pending;
    rctx.selected_indices = selected_indices;
    rctx.n_indices = n_indices;
    rctx.selected_idx = selected_idx;
    rctx.was_skip = was_skip;
    rctx.actor = actor;
    rctx.mode = mode;
    rctx.is_select = is_select;
    rctx.eff = eff;
    rctx.host = host;
    rctx.replacement_actor = replacement_actor;
    rctx.def = def;
    rctx.target_selection_eff = target_selection_eff;
    rctx.cont = cont;
    rctx.cont_from = cont_from;
    rctx.kind = kind;
    rctx.entry_actor = entry_actor;
    rctx.decline = decline;
    int mode_result = RB_RESUME_FALLTHROUGH;
    if (mode == RB_RESUME_CONTINUE_SIBLINGS) { mode_result = choice_mode_continue_siblings(&rctx); }
    else if (mode == RB_RESUME_LOOK_POOL) { mode_result = choice_mode_look_pool(&rctx); }
    else if (mode == RB_RESUME_POSITION) { mode_result = choice_mode_position(&rctx); }
    else if (mode == RB_RESUME_AUTO_ABILITY) { mode_result = choice_mode_auto_ability(&rctx); }
    else if (mode == RB_RESUME_DRAW_GATE) { mode_result = choice_mode_draw_gate(&rctx); }
    else if (mode == RB_RESUME_KEEP_SHUFFLE) { mode_result = choice_mode_keep_shuffle(&rctx); }
    else { mode_result = choice_answer_generic(&rctx); }
    if (mode_result != RB_RESUME_FALLTHROUGH) return mode_result;
    /* ONE guarded pending_actions drain before the keepalive trees are freed:
       if any answer arm left unexecuted sequential/wrapper tail parked with no
       prompt open, run it through the single runner now (inline activation
       tails live there too, so the old activation_next_child cursor is gone).
       Idempotent because the runner detaches the batch and requeues on pause. */
    if (!rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
        rb_queue_resume_pending_actions(g);
    if (!rb_has_pending_choice(g))
        rb_queue_reap_paused_keep(g);
    RB_DEBUG_LOG( "[CHOICE_RESUME_END] pending=%d state=%d options=%d reprompt=%d pend_act=%d\n",
            rb_has_pending_choice(g), g->queue.state,
            rb_resolver_choice_options_count(g),
            rb_resolver_choice_reprompt_pending(g), rb_queue_has_pending_actions(g));
    if (rb_has_pending_choice(g)) {
        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    } else {
        g->queue.state = RB_QUEUE_IDLE;
        if (rb_debug_enabled("RB_DRAIN_TRACE"))
            RB_DEBUG_LOG( "[TAIL_ENTER] cur=%d n=%d state=%d\n",
                    g->queue.cur, g->queue.n_entries, g->queue.state);
        if (!rb_has_pending_choice(g))
            rb_queue_reap_paused_keep(g);
        if (rb_resolver_activation_valid(g)) {
            RB_DEBUG_LOG( "MARK:free_keepalive pending=%d\n", g->queue.has_pending);
            fflush(stderr);
            rb_resolver_clear_activation(g);
        }
        /* The post-cost effect arm's decode (cost.c): no choice remains, so
           every continuation into it has been consumed. */
        rb_resolver_clear_cont(g);
        /* abilities.rs:2293-2316: the each_time arm of finish_paid_ability is
           scoped to a LiveStart/LiveSuccess resolution, and Rust settles it on
           the answered entry BEFORE the process loop advances. For those the
           tail below must run first (measured: victory road T2, two
           ライブ開始時 members -- only the second one armed the each_time).
           Every other trigger keeps the historical drain-first order: draining
           first is what lets a 自動 watcher's own re-trigger settle within the
           same answer (measured: parity_jidou_life B1 re-offered a third
           position prompt otherwise). */
        int tail_first = 0;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *e0 = &g->queue.entries[g->queue.cur];
            tail_first = e0->effect_started &&
                (rb_trigger_is(e0->trigger, RB_TSTR_LIVE_START) ||
                 rb_trigger_is(e0->trigger, RB_TSTR_LIVE_SUCCESS));
        }
        /* Was the answered prompt the Rule 9.5.3 ordering tie (SelectAutoAbility)
           rather than a sub-choice inside the ability? Rust sets the
           depth_first_cutoff ONLY in resume_auto_ability_choice
           (turn/actions/mod.rs:1630-1663); a sub-choice answer goes through
           resume_queue_with_choice -> FinishPaid -> finish_paid_ability ->
           process_with_completed_key -> process_pending_auto_abilities with no
           cutoff, so 2+ each_time watchers queued by that resolution DO raise
           SelectAutoAbility (measured: live_each_time_victory_road T13, two
           Victory Road copies in the live zone -> SelectAutoAbility:0 after the
           SelectHeartColor answer). */
        int answered_auto_order = (saved_pending.kind == RB_CHOICE_SELECT_AUTO_ABILITY);
        /* Rust turn/actions/mod.rs:1630-1663 (resume_auto_ability_choice):
           the cutoff is the queue length BEFORE the answered entry resolves.
           Entries queued past it (each_time watchers fired by this very
           resolution) are drained depth-first and never join the ordering
           prompt's option pool; only then does the process loop re-enter.
           Without the cutoff the tail's plain drain resolved the remaining
           stale ライブ開始時 entries itself, so no second ordering prompt
           could ever appear (measured: A_T17 choice 2). */
        int resume_cutoff = g->queue.n_entries;
        /* The answered resolution is finished: Rust's complete_current() marks
           the entry done (queue.rs:437-451) after the resolver finishes. The C
           left it started-but-uncompleted, so it stayed AVAILABLE and the next
           trigger saw a phantom tie -> a Rule 9.5.3 ordering prompt where none
           belongs (measured: parity_target_player c4 and parity_conditions go
           red only when the ordering prompt is enabled).

           ORDER MATTERS: this tail is Rust's finish_paid_ability
           (turn/actions/mod.rs:1962-2030), which triggers each_time and
           completes the entry it just resolved BEFORE the process loop moves
           on to the next one. The C used to drain FIRST and re-read
           g->queue.cur afterwards; when that drain started the NEXT entry (cur
           moved on), the answered entry was never triggered, its use was never
           recorded and it was never completed. Measured: victory road T2, two
           ライブ開始時 members -- only the second one armed the each_time.

           It also has to complete BEFORE the drain now that the drain raises
           the Rule 9.5.3.2 ordering prompt: an answered entry left
           started-but-uncompleted was counted by par_available_for as a third
           option and the prompt re-fired after every answer (measured:
           maki_debut_pay_cost_opponent_waits_one). Rust completes before
           process_pending_auto_abilities for every answer, not only the
           LiveStart tail. */
        int post_scan_ran = 0;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
            if (rb_debug_enabled("RB_MOVE_TRACE"))
                RB_DEBUG_LOG( "[RESUME_COMPLETE] cur=%d n=%d cid=%d ab=%d started=%d completed=%d pend_act=%d opt=%d trig='%s'\n",
                        g->queue.cur, g->queue.n_entries, ce->card_id, ce->ability_idx,
                        ce->effect_started, ce->completed, rb_queue_has_pending_actions(g),
                        ce->optional_cost_result, ce->trigger);
            /* Rust turn/actions/mod.rs:2018-2029 resume_queue_with_choice
               returns early when resume_auto_ability_choice handled the
               SelectAutoAbility answer: finish_paid_ability (and its
               complete_current + complete_and_scan) NEVER runs for that
               answer. Running it here on the still-started dummy/activation
               entry re-ran the post-resolution event scan and re-enqueued
               the same state-change watchers a second time. */
            if (!answered_auto_order && ce->effect_started && !ce->completed &&
                !rb_queue_has_pending_actions(g)) {
                /* abilities.rs:2293-2316 -- after a LiveStart/LiveSuccess
                   resolution, notify the each_time watchers on the resolving
                   member (skipped when the optional cost was declined). The
                   arm in rb_process_current_ability only runs on a resolution's
                   FIRST pass, so a prompted one never armed them. */
                if (ce->optional_cost_result != 0 && ce->card_id >= 0) {
                    const char *watch = NULL;
                    if (rb_trigger_is(ce->trigger, RB_TSTR_LIVE_START)) watch = RB_TSTR_LIVE_START;
                    else if (rb_trigger_is(ce->trigger, RB_TSTR_LIVE_SUCCESS)) watch = RB_TSTR_LIVE_SUCCESS;
                    if (watch) {
                        int seat = (ce->player_id[1] == '2') ? 1 : 0;
                        rb_trigger_each_time_for_member(g, seat, watch, ce->card_id);
                    }
                }
                /* The use is spent at RESOLUTION, and this tail IS the
                   resolution's completion. When the cost or the effect opened a
                   prompt, the drain's Early/Final records were both skipped
                   (each requires no open choice) and the resumed entry is
                   `effect_started`, which the drain's scan skips -- so the use
                   was never spent and 「ターン1回」 stayed re-activatable.
                   Rust records on the choice resume paths (choice.rs:3479 /
                   :3663). A DECLINED optional cost spends nothing:
                   optional_cost_skip_gate stops before the final record
                   (gates.rs:195-213), which is why the same
                   optional_cost_result != 0 test guards the each_time arm just
                   above.

                   The record is made WITHOUT decoding the ability: a use-map
                   entry for a printed ability that has no limit is never
                   consulted (the key is the printed (card, index) pair), and a
                   decode here allocates a whole effect tree in the middle of a
                   parked continuation -- measured on parity_search_reorder
                   rt/kasumi_q63_no_cost_paid, where that allocation recycled a
                   block the continuation still referenced and turned a latent
                   dangling read into SIGSEGV. Gained indices are left to the
                   drain's own records. */
                if (ce->optional_cost_result != 0 && ce->card_id >= 0 &&
                    ce->ability_idx >= 0 &&
                    ce->ability_idx < RB_GAINED_ABILITY_INDEX_BASE &&
                    !ce->use_limit_recorded) {
                    rb_record_ability_use(g, ce->card_id, ce->ability_idx);
                }
                /* Rust turn/actions/mod.rs:1941-1953 complete_and_scan: the
                   movement event scan for THIS resolution runs right after
                   complete_current(), with the completed resolver's own
                   Selection.moved_cards (Rust recently_moved_cards()) as the
                   watcher's trigger snapshot and condition evidence. C used to
                   fire only the NEXT move's per-move hook, so watchers were
                   enqueued against a later move's smaller batch. */
                int post_moved_n = 0;
                const int16_t *post_moved_src = rb_resolver_moved_cards(g, &post_moved_n);
                int16_t post_moved[RB_MAX_RECENTLY_MOVED];
                if (post_moved_n > RB_MAX_RECENTLY_MOVED)
                    post_moved_n = RB_MAX_RECENTLY_MOVED;
                for (int pm = 0; pm < post_moved_n; pm++)
                    post_moved[pm] = post_moved_src[pm];
                int post_key = ((int)ce->card_id << 16) | (ce->ability_idx & 0xFFFF);
                int post_pl = (ce->player_id[1] == '2') ? 1 : 0;
                rb_queue_complete_current(g);
                rb_post_completion_event_scan(g, post_pl, post_key,
                                              post_moved, post_moved_n);
                post_scan_ran = 1;
            }
        }
        /* turn/actions/mod.rs:1883-1935 `reprocess_ability` — the Rust
           continuation for an answer that settled the COST of an ability
           whose effect has not started (`ChoiceContinuation::Reprocess`).
           Rust stores the resolver back on the SAME entry and calls
           `process_current_ability()` directly; it does NOT scan the queue
           for a new standby ability. The C only drained generically below,
           which both (a) re-raised a Rule 9.5.3.2 ordering prompt over the
           still-uncompleted answered entry and any other standby entries,
           and (b) skipped the effect entirely when depth_first_cutoff was
           still set (measured: PL!HS-bp2-007-R two same-name live starts —
           after answering the discard SelectCard Rust re-entered the effect
           and opened its target SelectCard:1, while the C raised
           SelectAutoAbility:0). Mirror Rust: run THIS entry's effect first,
           and only then fall through to the completion/auto scan. */
        if (!rb_has_pending_choice(g) && !rb_queue_has_pending_actions(g)) {
            int oe = (g->queue.choice_entry >= 0 &&
                      g->queue.choice_entry < g->queue.n_entries)
                         ? g->queue.choice_entry
                         : g->queue.cur;
            if (oe >= 0 && oe < g->queue.n_entries) {
                RbQueueEntry *oe_e = &g->queue.entries[oe];
                if (!oe_e->is_dummy && oe_e->card_id >= 0 &&
                    !oe_e->completed && !oe_e->effect_started && oe_e->cost_paid) {
                    g->queue.cur = (uint8_t)oe;
                    g->queue.state = RB_QUEUE_IDLE;
                    rb_process_current_ability(g);
                    if (!g->queue.has_pending && oe < g->queue.n_entries &&
                        !g->queue.entries[oe].completed)
                        g->queue.entries[oe].completed = 1;
                    if (rb_has_pending_choice(g)) {
                        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                        return 1;
                    }
                }
            }
        }
        /* Rust turn/actions/mod.rs:1941-1956 `complete_and_scan` runs ONE
           post-resolution event-bus scan for EVERY choice-resumed ability,
           keyed by the completing ability and carrying that resolution's own
           `Selection.moved_cards`. The block above performs it when the
           answered ability owns a started queue entry. An inline activation
           (no queue entry at all) left `cur` naming a standby 自動 watcher
           with effect_started=0, so the scan never ran: the second appearance
           watcher was never queued and the Rule 9.5.3.2 SelectAutoAbility
           ordering prompt disappeared (measured: PL!N-PR-033-PR's 自動 after
           PL!S-bp6-008-R's revival).
           The debut-side post-loop TAS scan clears batch_triggered_keys
           (move.c), mirroring Rust queue.rs:243, so the second scan sees a
           fresh event batch. */
        int deferred_debut_scan = g->debut_scan_deferred;
        g->debut_scan_deferred = 0;
        if (!post_scan_ran && !rb_has_pending_choice(g) &&
            saved_pending.kind != RB_CHOICE_SELECT_AUTO_ABILITY &&
            deferred_debut_scan) {
            int post_moved_n = 0;
            const int16_t *post_moved_src = rb_resolver_moved_cards(g, &post_moved_n);
            int16_t post_moved[RB_MAX_RECENTLY_MOVED];
            if (post_moved_n > RB_MAX_RECENTLY_MOVED)
                post_moved_n = RB_MAX_RECENTLY_MOVED;
            for (int pm = 0; pm < post_moved_n; pm++)
                post_moved[pm] = post_moved_src[pm];
            int post_key = host >= 0 ? (host << 16) : -1;
            rb_post_completion_event_scan(g, actor, post_key,
                                          post_moved, post_moved_n);
        }
        if (!tail_first) {
            /* Rust complete_and_scan (turn/actions/mod.rs:1941-1956) re-enters
               process_with_completed_key -> process_pending_auto_abilities
               with depth_first_cutoff still set, NOT the generic drain: the
               stale entries before the cutoff join the ordering-prompt pool
               alone, and watchers queued past it are drained depth-first.
               Calling rb_drain_ability_queue here let the rule-9.5.3.2 prompt
               fire over BOTH (hanabiko_baton_touch_replaced_triggers: expected
               SelectCard:1, got SelectAutoAbility:0). */
            if (g->depth_first_cutoff)
                rb_process_pending_auto_abilities_for_player(g, entry_actor);
            else
                rb_drain_ability_queue(g);
            /* The drain may have started the NEXT entry and parked a prompt
               from its cost (e.g. LL-bp2-001-R+'s optional any-number hand
               cost). Rust's process loop yields to the host at that point and
               keeps the queue intact; falling through to RESUME_COMPLETE and
               rb_batch_end_cleanup -> rb_queue_clear_completed compacted the
               entries under the open prompt, so the answer resumed the wrong
               entry and re-prompted forever (measured: seed 1353449473
               decks=0/3 first=0, Performance step cap, host 3080 loop). */
            if (rb_has_pending_choice(g)) {
                g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                return 1;
            }
            resume_cutoff = g->queue.n_entries;
        }
        /* One drain, AFTER the answered entry is retired when the tail ran
           first: Rust's process loop only continues once complete_current has
           advanced (queue.rs:437-451, turn/actions/mod.rs:2026-2030). The
           watcher entries the arm above enqueued resolve here too (measured R9
           without any drain: two 1383 entries enqueued, no QUEUE_EXEC).

           DEPTH-FIRST, THEN RE-ENTER (Rust queue.rs:167-200 and
           turn/actions/mod.rs:1658-1663): entries queued past `resume_cutoff`
           are resolved here so they never join the ordering prompt's pool,
           and the stale entries before the cutoff are handed back to
           rb_process_pending_auto_abilities, which raises the next
           SelectAutoAbility when 2+ remain (A/T17 choice 2). The old plain
           rb_drain_ability_queue resolved the stale ライブ開始時 entries
           itself, so the ordering prompt could never be reached.

           Scoped to the LiveStart/LiveSuccess tail (`tail_first`): that is the
           batch whose each_time watchers Rust drains past a cutoff. For every
           other answer the historical pre-completion drain above is kept
           verbatim, so no unrelated prompt stream changes. */
        if (tail_first && !rb_has_pending_choice(g) && !answered_auto_order) {
            /* Sub-choice answer inside a LiveStart/LiveSuccess resolution:
               Rust's resume_queue_with_choice -> FinishPaid ->
               finish_paid_ability -> complete_and_scan ->
               process_with_completed_key -> process_pending_auto_abilities
               (turn/actions/mod.rs:2123-2173, 1927-1957, 984-988). No
               depth_first_cutoff is set, so watchers queued by the tail stay
               in the option pool and 2+ of them raise SelectAutoAbility. */
            rb_process_pending_auto_abilities_for_player(g, entry_actor);
        }
        if (tail_first && !rb_has_pending_choice(g) && answered_auto_order) {
            int pid_seat = -1;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                const char *pid = g->queue.entries[g->queue.cur].player_id;
                if (pid && pid[0]) pid_seat = (pid[1] == '2') ? 1 : 0;
            }
            int dguard = 0;
            int outer_sel = g->queue.sel_owner;
            while (!rb_has_pending_choice(g) && dguard++ < 50) {
                int new_idx = -1;
                for (int i = resume_cutoff; i < g->queue.n_entries; i++) {
                    if (!rb_queue_is_entry_available(g, i)) continue;
                    if (pid_seat >= 0) {
                        const char *owner = rb_queue_entry_player_id(g, i);
                        if (owner && ((owner[1] == '2' ? 1 : 0) != pid_seat)) continue;
                    }
                    new_idx = i;
                    break;
                }
                if (new_idx < 0) break;
                g->queue.cur = new_idx;
                g->queue.state = RB_QUEUE_IDLE;
                /* The same per-entry Selection context the drain establishes
                   (ability_queue.c:1968 fresh-entry reset, :2126 owner swap).
                   Without it the previous entry's picked cards leaked into this
                   one's move (measured: karin ab#1 moved n=2 with first=567 --
                   the ab#0 change_state target -- instead of the one selected
                   Nijigasaki card). */
                {
                    RbQueueEntry *ne = &g->queue.entries[new_idx];
                    if (!ne->cost_paid && !ne->effect_started) {
                        g->n_selected_cards = 0;
                        rb_resolver_moved_clear(g);
                    }
                }
                rb_selection_enter(g, new_idx);
                rb_process_current_ability(g);
                if (!g->queue.has_pending && new_idx < g->queue.n_entries)
                    g->queue.entries[new_idx].completed = 1;
            }
            rb_selection_enter(g, outer_sel);
            if (!rb_has_pending_choice(g))
                rb_process_pending_auto_abilities_for_player(g, entry_actor);
        }
        /* Rust's answer-completion path retires the one-batch state after the
           queue drains (queue.rs:241-250; reached via the completion arms of
           turn/actions/mod.rs, e.g. complete_skipped_ability :1856-1866).
           Re-entering rb_process_pending_auto_abilities here would also run
           the post-loop TAS scan over the still-set movement batch, which
           measured as a regression (parity_look_reveal's second max prompt was
           consumed). The cleanup alone is what the next event needs: measured
           on parity_mill_deck's Q233 re-trigger, where the stale re-scan guard
           and batch key vetoed the second discard event.

           The re-entry above runs only when its own depth-first drain found no
           open prompt, and the batch cleanup below still runs last, so the
           one-batch state is retired exactly as before.

           A prompt opened by that tail (measured: seed 1353449473 decks=3/1
           first=0, the optional hand cost of 3018 opened while the tail_first
           loop resolved the next LiveStart entry) must yield to the host
           BEFORE the cleanup: clear_completed compacts the queue, which
           renumbers the entry the prompt belongs to (cur 2 -> 1, n 5 -> 3)
           and the answer then resumes the wrong entry forever. */
        if (rb_has_pending_choice(g)) {
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            return 1;
        }
        rb_batch_end_cleanup(g);
    }
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef self
#undef saved_pending
#undef sel_multi
#endif
}

static int rb_resume_with_choice_indices_internal(GameState *g, const int *selected_indices,
                                                   int n_indices)
{
    int saved = g ? g->queue.sel_owner : -1;
    int saved_activating = g ? g->activating_card : -1;
    if (g && rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[ANSWER_OUTER] saved_act=%d kind=%d target=%s host=%d\n",
                saved_activating, g->queue.pending.kind, g->queue.pending.target,
                rb_resolver_resume_host(g));
    if (g) {
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[ANSWER_ENTRY_SEL] choice_entry=%d sel_owner=%d n_sel=%d cur=%d\n",
                    g->queue.choice_entry, g->queue.sel_owner, g->n_selected_cards, g->queue.cur);
        rb_selection_enter(g, g->queue.choice_entry);
        /* resolver.rs:1317 -- `gs.activating_card = activating_card` is published
           for the WHOLE resolution and survives the prompt round trip (the
           resolver outlives the choice). The C answer is a fresh frame with the
           field already restored to its outer value (-1), so a per-unit score
           grant at the tail read act=-1 and found no recipient
           (PL!N-sd2-027-P waited three members, computed units=3, applied to
           nobody). Re-publish the answered entry's card for the duration of the
           answer; restore afterwards so nothing leaks into the next action. */
        int owner_idx = g->queue.cur;
        /* The answered entry is the prompt's own entry (Rust's
           WaitingForChoice entry_index), not the drain's scan position. */
        if (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
            owner_idx = g->queue.choice_entry;
        /* The minted DUMMY entry (ability_queue.c queue_mint_dummy_entry)
           carries card_id -1, so the answer had no identity at all even
           though the parked prompt's host does: resume_host is the card
           the resolution ran for (resolver.rs:1317's activating_card, kept
           for the whole resolution). Same fallback and same reasoning as
           pos_swap_with_cause (choice.c:5249-5255). Measured Q203
           (PL!N-pb1-037-L): the energy activation recorded source 0, so
           the 『虹ヶ咲』 source filter could never match.

           The chain also runs with NO entry at all: the inline activation
           path (cur 0, n_entries 0) is exactly that shape, and there
           activating_card has already unwound to 0 when the hand-cost prompt
           is answered. rb_master_seat then read owner_of_card(0), the stale
           queue.actor was kept, and the continuation drew for the WRONG seat
           (measured: parity 09_activate -- p1 drew while p0 paid the
           discard). resume_host is the parked prompt's host, the only
           surviving identity on that path.

           ORDER: a preserved activating_card beats resume_host. Rust owns
           activating_card for the WHOLE resolution (resolver.rs:1161) and
           the position prompt only borrows resume_host for the card being
           PLACED, so resume_host is the deployed member while the
           resolution still belongs to its activator. MEASURED (I):
           saved_act=3006, host=3007 at the position answer; taking host
           made the change_state tail wait the deployed member instead of
           近江彼方 (Rust deployed_member_blade_heart_wait_test.rs:38-53).
           activating_card is only -1 when nothing preserved it. */
        int cid = -1;
        if (owner_idx >= 0 && owner_idx < g->queue.n_entries)
            cid = g->queue.entries[owner_idx].card_id;
        if (cid < 0 && g->activating_card > 0) cid = g->activating_card;
        if (cid < 0 && rb_resolver_resume_host(g) >= 0) cid = rb_resolver_resume_host(g);
        if (cid >= 0) g->activating_card = cid;
    }
    int r = rb_resume_with_choice_indices_impl(g, selected_indices, n_indices);
    if (g && !rb_has_pending_choice(g)) rb_selection_enter(g, saved);
    /* Keep activating_card while a NEW prompt is open: the resolution it names
       is still paused, not finished (resolver.rs:1161/finish_ability_resolution
       is the only clear). */
    if (g && !rb_has_pending_choice(g)) g->activating_card = saved_activating;
    /* Rust resume_queue_with_choice tail (actions/mod.rs:2043-2047 and
       :2169-2173): once the answered choice leaves NO prompt open and a
       performance window is suspended (pending_performance in Rust, the
       performance_resume_* save in C — live.c:919), re-enter
       execute_performance_phase immediately instead of waiting for another
       host Pass. Without this, a yell that raised SelectAutoAbility stayed in
       PH Perform (1st) with its revealed yell cards still in the reveal pool
       and never advanced to Perform (2nd) (PH Perform (2nd) vs (1st) bucket). */
    if (g && !rb_has_pending_choice(g) && g->performance_resume_pending) {
        extern void rb_execute_performance_phase(GameState *g, int is_first);
        rb_execute_performance_phase(g, g->phase == RB_PHASE_PERFORMANCE);
    }
    return r;
}

int rb_resume_with_choice(GameState *g, int selected_idx)
{
    int index = selected_idx;
    return rb_resume_with_choice_indices_internal(
        g, &index, selected_idx < 0 ? 0 : 1);
}

int rb_resume_with_choice_indices(GameState *g, const int *indices, int n_indices)
{
    if (n_indices <= 0 || !indices)
        return rb_resume_with_choice_indices_internal(g, NULL, 0);
    return rb_resume_with_choice_indices_internal(g, indices, n_indices);
}

/* ── resolver base lifecycle + pending-action resume (moved out of choice.c,
   P2 step 11) ─────────────────────────────────────────────────────────────── */

extern void rb_move_execute_selected_cards_from_zone(GameState *g, int actor, const char *zone,
    const int *indices, int n_indices, const char *card_type, int cost_limit,
    const char *cost_limit_op, int cost_total, const char *cost_total_op,
    const char *group, const char *const *characters, int n_characters,
    const char *target_player_id);

void rb_resolver_clear_choice_meta(RbAbilityResolver *self) {
    if (!self) return;
    self->choice_card_no = 0;
    self->conditional_choice = 0;
    self->sub_choice_created = 0;
    self->has_pending_choice = 0;
    self->has_pending_reprompt = 0;
    self->has_pending_reprompt_choice = 0;
    if (self->gs) rb_clear_pending_choice(self->gs);
}
void rb_resolver_clear_choice_state(RbAbilityResolver *self) {
    if (!self) return;
    memset(&self->pending_choice, 0, sizeof(self->pending_choice));
    self->n_selected_cards = 0;
    self->n_moved_cards = 0;
    self->n_formation_plan = 0;
    rb_resolver_clear_choice_meta(self);
}
void publish_selected_cards(RbAbilityResolver *self)
{
    if (!self || !self->gs || self->n_selected_cards <= 0) return;
    GameState *g = self->gs;
    for (int i = 0; i < self->n_selected_cards; i++) {
        int cid = self->selected_cards[i];
        int exists = 0;
        for (int j = 0; j < g->n_selected_cards; j++)
            if (g->selected_cards[j] == cid) { exists = 1; break; }
        if (!exists && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
}

int rb_resolver_clear_choice_state_and_resume(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    publish_selected_cards(self);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(self->gs);
    return 0;
}

/* Alias of clear_choice_state_and_resume (choice.rs:3446-3449): clear state
    then resume pending actions. Kept as a separate symbol for callers that
    mirror the Rust `…_and_resume2` dispatch site. */
int rb_resolver_clear_choice_state_and_resume2(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    publish_selected_cards(self);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(self->gs);
    return 0;
}

/* mirror choice.rs:reschedule_pending_choice — re-store the pending choice so
    the host sees an outstanding prompt after a handler consumed it mid-flight. */
void rb_resolver_reschedule_pending_choice(GameState *g) {
    if (!g) return;
    rb_resolver_store_pending_choice(g);
}

/* mirror choice.rs:execute_selected_cards_from_zone — validate + apply a
    zone-card selection through the move executor (filters, cost limits,
    group/character restrictions all live in the move executor). */
void rb_resolver_execute_selected_cards_from_zone(RbAbilityResolver *self, GameState *g,
                                                   const char *zone, const int *indices, int n_indices,
                                                   const char *card_type, int cost_limit,
                                                   const char *cost_limit_op, int cost_total,
                                                   const char *cost_total_op, const char *group,
                                                   const char *const *characters, int n_characters,
                                                   const char *target_player_id) {
    if (!self || !g) return;
    int actor = self->actor >= 0 ? self->actor : choice_pending_seat(g, g->active);
    rb_move_execute_selected_cards_from_zone(g, actor, zone, indices, n_indices,
                                             card_type, cost_limit,
                                             cost_limit_op ? cost_limit_op : "<=",
                                             cost_total, cost_total_op, group,
                                             characters, n_characters, target_player_id);
    /* The prompted move completes here, after compound.c's step loop already
       returned; refresh its carried 「last move moved」 verdict so the gated
       consequence after the move (compound.rs:405-423) still runs. */
    {
        extern void rb_compound_note_last_move_moved(GameState *g, int moved_any);
        rb_compound_note_last_move_moved(g, g->n_recently_moved > 0 ||
                                            self->n_moved_cards > 0);
    }
    /* handlers.rs:485 -- the order prompt is a SUB-CHOICE: `sub_choice_created`
       makes finalize_choice preserve it instead of clearing the pending choice
       (a plain drain wiped the "order" prompt in parity_realcard_walkthrough D2).
       "order" is the prompt's own target, so this is exact. */
    if (g->queue.has_pending &&
        choice_target_kind(g->queue.pending.target) == RB_CTK_ORDER)
        self->sub_choice_created = 1;
}

/* mirror choice.rs:handle_select_cards_looked_at — delegate to the move-side
    handler (owns pool removal, destination, discard-remaining). */
void rb_resolver_handle_select_cards_looked_at(RbAbilityResolver *self, GameState *g,
                                               const int *indices, int n_indices,
                                               const char *destination, int discard_remaining) {
    if (!self || !g) return;
    int actor = self->actor >= 0 ? self->actor : choice_pending_seat(g, g->active);
    rb_move_handle_select_cards_looked_at(g, actor, indices, n_indices,
                                          destination, discard_remaining);
}

/* mirror draw.rs:move_non_selected_hand_to_deck_bottom — cards in the hand at
    prompt time that were NOT selected return to the deck bottom. */
void rb_resolver_move_non_selected_hand_to_deck_bottom(GameState *g, const char *target_player,
                                                       const int *snapshot, int snapshot_n) {
    if (!g || !snapshot) return;
    int pl = 0;
    if (target_player) {
        if (rb_target_player_from_str(target_player) == RB_TARGET_OPPONENT) {
            int own = choice_master_seat(g, g->active);
            pl = own ^ 1;
        }
        else if (!strcmp(target_player, "player2")) pl = 1;
    }
    RbPlayer *P = &g->p[pl];
    for (int i = 0; i < snapshot_n; i++) {
        int cid = snapshot[i];
        int found = -1;
        for (int h = 0; h < P->hand.n; h++)
            if (P->hand.cards[h] == cid) { found = h; break; }
        if (found < 0) continue;
        for (int k = found; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k+1];
        P->hand.n--;
        if (P->deck.n < RB_MAX_ZONE) {
            for (int d = P->deck.n; d > 0; d--) P->deck.cards[d] = P->deck.cards[d-1];
            P->deck.cards[0] = cid;
            P->deck.n++;
        }
    }
}

/* --- resolver source card id --- */
int rb_resolver_source_card_id(const GameState *g) {
    if (!g) return -1;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries && g->queue.entries[cur].card_id >= 0)
        return g->queue.entries[cur].card_id;
    return g->activating_card >= 0 ? g->activating_card : -1;
}

/* --- resume_execution (choice.rs:58) --- */
typedef struct RbExecutionContext { int kind; int step; char destination[32]; } RbExecutionContext;
int rb_resolver_resume_execution(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    /* Rust: if matches(context, LookAndSelect{..}) && pending_choice.is_none() then execution_context=None */
    if (self->execution_context) {
        RbExecutionContext *ec = (RbExecutionContext*)self->execution_context;
        if (ec->kind == 1 && !self->has_pending_choice && !rb_has_pending_choice(self->gs)) {
            self->execution_context = NULL;
            if (self->exec_ctx) self->exec_ctx = NULL;
        }
    }
    if (self->gs) rb_drain_ability_queue(self->gs);
    return 0;
}
int rb_resolver_resume_execution_with_ctx(RbAbilityResolver *self, void *ctx) {
    if (!self) return -1;
    if (ctx && ((RbExecutionContext *)ctx)->kind == 1 && !self->has_pending_choice && self->gs && !rb_has_pending_choice(self->gs)) {
        self->execution_context = NULL;
    }
    return rb_resolver_resume_execution(self);
}
/* Continuation enum mirrors Rust Continuation (choice.rs:22) */
typedef enum { RB_CONT_IMMEDIATE=0, RB_CONT_DEFERRED_SELECT_CARD=1, RB_CONT_DEFERRED_OTHER=2 } RbContinuation;

/* choice/mod.rs:161-171 -- the repeat feeder. ONE action per prompt: pop the
   next repeat action into the entry's pending list and raise the Repeat?
   prompt; a Stop (optional_cost_result == Some(false)) clears the list instead.
   The list is owned by the current resolver (RbResolverState.awaiting.pending_repeat_actions).
   Non-static: compound.c calls it right after extending the list. */
extern void rb_queue_clear_repeat_actions(GameState *g);
extern void rb_queue_adopt_pending_action(GameState *g, AbilityEffect *next);
int rb_queue_feed_repeat(GameState *g, int actor) {
    if (!g) return 0;
    RbResolverState *r = rb_cur_resolver(g);
    RbEffectPtrVec *ra = r ? &r->awaiting.pending_repeat_actions : NULL;
    RB_DEBUG_LOG( "[REPEAT_FEED] pending_choice=%d list=%d cur=%d n=%d\n",
            rb_has_pending_choice(g), ra ? ra->n : 0,
            g->queue.cur, g->queue.n_entries);
    if (rb_has_pending_choice(g)) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries &&
        g->queue.entries[cur].optional_cost_result == 0) {
        rb_queue_clear_repeat_actions(g);
        return 0;
    }
    if (!ra || ra->n == 0 || !ra->v[0]) return 0;
    /* P2 step 7: pending_repeat_actions is a non-owning view of arena roots.
       The adopted pending action is an OWNED clone, so clone it out of the
       arena root before transferring ownership to the queue entry. */
    AbilityEffect *next = rb_effect_deep_clone(ra->v[0]);
    if (!next) return 0;
    for (int i = 1; i < ra->n; i++) ra->v[i - 1] = ra->v[i];
    ra->v[--ra->n] = NULL;
    rb_queue_adopt_pending_action(g, next);
    if (actor < 0 || actor > 1) actor = g->active;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, 1,
                   "pay_optional_cost:skip_optional_cost");
    rb_choice_set_description(&g->queue.pending, "Repeat?");
    return 1;
}

/* Faithful port of choice.rs:75 resume_pending_actions.
   Mirrors Rust exactly: take_pending_actions → loop with spawn_context.target,
   discriminant strip, merge remaining, cancel_remaining_commands check,
   was_stopped (optional_cost_result==Some(false)), pending_repeat feed, reprompt. */
int rb_resolver_resume_pending_actions(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    GameState *gs = self->gs;
    /* choice.rs:120 `self.spawn_context.target = effect.target.clone()` — Rust
       republishes the seat from EACH parked effect before running it, and
       pause_for_choice reads it back off the entry (queue.rs:335-339) to stamp
       the answering player. RbQueueEntry.spawn_target is the C's only carrier
       for that field, and rb_resolver_spawn_target is its only writer, so an arm
       that lost its seat still stamps its prompt with the right player. */
    if (self->spawn_target_set)
        rb_resolver_spawn_target(self, gs, self->spawn_target);
    /* choice.rs:114-135 — run the parked batch.

       MEASURED, DO NOT "FIX" THE DISCARD BLINDLY. This body used to call
       rb_queue_take_pending_actions, which takes ownership of the batch, frees
       every effect in it, and returns only the COUNT (ability_queue.c:881-886),
       and the loop then called rb_drain_ability_queue(gs) n_pending times
       without ever executing what it had just destroyed. That discard is real,
       but executing the batch here is measurably WRONG in this port, in two
       independent faithful forms:

         (a) delegating to rb_queue_resume_pending_actions (ability_queue.c:899,
             which drives entry.pending_actions and stamps entry.effect_started);
         (b) this file's own mirror of choice.rs:117-135 — take the batch by
             ownership via rb_queue_take_pending_actions_owned, rb_execute_effect_ex
             each one, and rb_queue_repark_pending_actions the remainder on a new
             choice.

       Both were built against a frozen snapshot of every other object file, with
       only choice.o differing, and run side by side over 22 suites:

           variant                       parity_cce_gaps   parity_sequential   total
           pristine choice.o                     106                153       1254
           (a) rb_queue_resume_pending_actions   114 (+8)           160 (+7)   1197
           (b) faithful choice.rs loop           114 (+8)           160 (+7)   1202
           leave the batch alone                 106 ( 0)           152 (-1)   1181

       So the batch's effects are already executed by the C entry path by the
       time control reaches here, and running them a second time double-counts
       (parity_cce_gaps h1/h2/h4 Q157/Q158 blade cases are the tell). Whatever
       Rust's in_flight tail means semantically, in the C the "discard" is load
       bearing. Executing here is a net LOSS of 16-21 suites' worth of checks and
       contributes none of the wins, so the loop is left not executing.

       rb_queue_resume_pending_actions is therefore NOT called from this site; it
       is not left orphaned — ability_queue.c owns the queue-side re-park and it
       is the right tool only for a batch that genuinely has not been run. */
    /* Single-runner convergence (2026-12-26): every entry.pending_actions slot
       is an UNEXECUTED owned clone, so the one drain runs them all in order and
       stops at the first new choice, requeueing the outer remainder after any
       inner remainder ([inner..., outer...]). No ran flags, no tree walk. */
    int n_pending = rb_queue_resume_pending_actions(gs);
    if (self->has_pending_choice || rb_has_pending_choice(gs)) {
        if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
            gs->queue.entries[gs->queue.cur].effect_started = 1;
        }
        return 0;
    }
    if (n_pending > 0) rb_drain_ability_queue(gs);
    /* All pending consumed without new choice — check Stop for repeat prompt (choice.rs:116-127) */
    int was_stopped = 0;
    if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
        RbQueueEntry *e = &gs->queue.entries[gs->queue.cur];
        was_stopped = (e->optional_cost_result == 0); /* Some(false) */
    }
    if (was_stopped) {
        if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
            gs->queue.entries[gs->queue.cur].effect_started = 1;
        }
    }
    /* choice/mod.rs:161-171 -- the repeat feeder owns the ONE repeat prompt
       (pending_repeat_actions). The former count-only arm here built a
       second SelectTarget with target "repeat" (no answer arm) from
       self->pending_deferred_costs, a stack-local field no caller sets; it
       was dead and duplicated the feeder. */
    if (!rb_has_pending_choice(gs) && !self->has_pending_choice)
        rb_queue_feed_repeat(gs, choice_master_seat(gs, gs->active));
    if (self->has_pending_reprompt_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        self->has_pending_reprompt_choice = 0;
    }
    return 0;
}
/* Faithful port of choice.rs:149 finalize_choice — looked_at preservation + Continuation */
int rb_resolver_finalize_choice(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    GameState *gs = self->gs;
    int is_actual_looked_at = 0;
    if (self->pending_choice.kind == RB_CHOICE_SELECT_CARD && !strcmp(self->pending_choice.zone, "looked_at"))
        is_actual_looked_at = 1;
    else if (gs->queue.pending.kind == RB_CHOICE_SELECT_CARD && !strcmp(gs->queue.pending.zone, "looked_at"))
        is_actual_looked_at = 1;
    int has_pending_sequential = rb_queue_has_pending_actions(gs);
    int is_initial_looked_at = 0;
    if (is_actual_looked_at && has_pending_sequential) {
        if (self->execution_context) {
            RbExecutionContext *ec = (RbExecutionContext*)self->execution_context;
            is_initial_looked_at = (ec->kind == 1 && ec->step == 0);
        } else {
            is_initial_looked_at = 1; /* fallback: preserve if looked_at with pending */
        }
    }
    int should_preserve = is_initial_looked_at && has_pending_sequential;
    int sub_choice = self->sub_choice_created;
    self->sub_choice_created = 0;
    /* A NEW prompt raised by the sub-effect this answer ran: the answer's OWN
       prompt was cleared before dispatch, so anything standing here now belongs
       to the next step and must not be wiped. Scoped to the measured shape --
       PL!S-pb2-006-PP's deck_top_or_bottom placement (move.c:2800-2822), which
       the opponent-hand pick starts once per taken card. A blanket "keep any
       pending prompt" here re-ran the answered ability on PL!N-bp5-011-AR, so
       the guard names the one prompt it is proven for. Rust keeps it: the mover
       returns Ok(Choice) and the resolver awaits the answer. */
    if (!should_preserve && !sub_choice && rb_has_pending_choice(gs) &&
        gs->queue.pending.is_deck_placement) {
        self->has_pending_choice = 1;
        return 0;
    }
    /* pay_deferred_costs now that player confirmed (choice.rs:176).
       Rule 9.4.2.2: a cost made of several actions is paid in text order --
       these are the binary sub-costs parked ahead of the choice. */
    rb_pay_deferred_costs(gs, choice_master_seat(gs, gs->active), NULL);
    if (!should_preserve && !sub_choice) {
        self->has_pending_choice = 0;
        rb_clear_pending_choice(gs);
        memset(&self->pending_choice,0,sizeof(self->pending_choice));
    }
    rb_resolver_resume_execution(self);
    int has_pending = rb_queue_has_pending_actions(gs);
    int was_select_card = (gs->queue.pending.kind == RB_CHOICE_SELECT_CARD) ||
                          (self->pending_choice.kind == RB_CHOICE_SELECT_CARD);
    RbContinuation cont;
    if (sub_choice) cont = RB_CONT_IMMEDIATE;
    else if (has_pending && was_select_card) cont = RB_CONT_DEFERRED_SELECT_CARD;
    else if (has_pending) cont = RB_CONT_DEFERRED_OTHER;
    else cont = RB_CONT_IMMEDIATE;
    switch (cont) {
        case RB_CONT_DEFERRED_SELECT_CARD:
            self->has_pending_choice = 0;
            rb_clear_pending_choice(gs);
            rb_resolver_resume_pending_actions(self);
            break;
        case RB_CONT_DEFERRED_OTHER:
            rb_resolver_resume_pending_actions(self);
            break;
        case RB_CONT_IMMEDIATE:
        default:
            if (!sub_choice) rb_resolver_resume_pending_actions(self);
            break;
    }
    /* choice.rs:277-286 — a SequentialCost that yielded mid-payment
       (cost_paid_index < n_child) must pay its remaining sub-costs BEFORE
       the entry is marked cost_paid. */
    if (!sub_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(gs);
    }
    if (!sub_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        RbQueueEntry *e = (gs->queue.cur >=0 && gs->queue.cur < gs->queue.n_entries) ? &gs->queue.entries[gs->queue.cur] : NULL;
        if (e && !e->cost_paid && !e->effect_started) {
            /* An inline activation's prompt can park on cur=0 while entries[0]
               is a standby auto watcher for a DIFFERENT card (q338: host 3011
               vs entries[0].card_id 3010). Marking that unrelated entry
               cost_paid made rb_queue_try_auto_order_prompt skip it and
               silently resolve two tied abilities with no SelectAutoAbility
               ordering prompt. */
            int rw_host = rb_resolver_resume_host(gs);
            if (rw_host >= 0 && e->card_id >= 0 && rw_host != e->card_id) {
                if (rb_debug_enabled("RB_DRAIN_TRACE"))
                    RB_DEBUG_LOG( "[FINALIZE_COST_PAID_SKIP] cur=%d cid=%d ab=%d host=%d\n",
                            gs->queue.cur, (int)e->card_id, (int)e->ability_idx, rw_host);
            } else {
                e->cost_paid = 1;
            }
        }
    }
    return 0;
}
int rb_resolver_finalize_choice_with_ctx(RbAbilityResolver *self, void *ctx) {
    if (self) self->execution_context = ctx;
    return rb_resolver_finalize_choice(self);
}

/* --- reveal_selected_looked_at (choice.rs:230) --- */
void rb_resolver_reveal_selected_looked_at(GameState *g, const int *indices, int n_indices) {
    if (!g || !indices || n_indices <= 0) return;
    int source = rb_resolver_resume_host(g) >= 0 ? rb_resolver_resume_host(g) : rb_resolver_source_card_id(g);
    int looked_owner = choice_pending_seat(g, 0);
    for (int i = 0; i < n_indices; i++) {
        int idx = indices[i];
        /* Rust: idx < looked_at_cards.len(), then cid = looked_at[idx] */
        int cid = -1;
        if (idx >= 0) {
            int pool[RB_MAX_ZONE]; int n = rb_looked_at_pool(g, looked_owner, pool, RB_MAX_ZONE);
            if (idx < n) cid = pool[idx];
        }
        if (cid < 0) continue;
        rb_revealed_push(g, cid, RB_REVEAL_ABILITY);
        /* In Rust push_revealed_card also records source, owner, cause "ability" — mirrored via g->revealed_cards */
        (void)source; (void)looked_owner;
    }
    if (g->n_revealed > 0) {
        /* Rust logs [Turn N] P1 [[log_reveal_looked:n=X]] — C log via rule log if available */
    }
}

/* ── 「そうした場合」 gate (Rust choice.rs:307-321 `consume_deferred_gate`) ──
   Rust arms `in_flight.deferred_conditional_gate` when a parent-CONDITIONAL
   sequential pauses on a step that carries no condition of its own — the
   `conditional && !action.condition.is_none()==false && condition_failed==None
   && !is_opponent_action` test at compound/pause.rs:50-60, which compound.c:513
   already evaluates for the same tree — and on the next answer it DROPS the
   entry's parked tail when that answer selected nothing
   (choice.rs:312-320: `if indices.is_empty() { pending_actions.clear() }`).

   百生吟子 (PL!HS-PR-035-PR) is that shape: a `conditional` sequential whose
   optional first step is 「相手の控え室にあるメンバーカードを3枚選び、相手の
   デッキの下に好きな順番で置いてもよい。そうした場合、…ウェイトにする」.
   Declining the optional step must drop the WHOLE tail, not just the
   placement; the 「そうした場合」 rest is gated on the placement, so running it
   after a decline rests a member for nothing.

   The C cannot carry the arm across frames: `RbAbilityResolver` (choice.c:49)
   is memset to 0 at every entry point, and compound.c's
   `g_deferred_conditional_gate` is file-static and never read by anybody. The
   arm is therefore re-derived from the state the resume still holds:
     * the parked parent is a CONDITIONAL `sequential`  (pause.rs:54 `conditional`),
     * the prompt is the optional step's own allow_skip 「〜てもよい」 prompt,
     * the answer named no card at all                      (choice.rs:315).

   A SelectCard SKIP is NOT excluded, and the note that used to say so was
   wrong: it cited `handle_general_skip (result_handlers.rs:225-227)` and there
   is no `result_handlers.rs` in the tree. build_choice_result
   (turn/actions/mod.rs:1078-1087) turns EVERY SelectCard answer into
   `CardSelected { indices }` and never into `ChoiceResult::Skip`, so a declined
   optional SelectCard still reaches consume_deferred_gate (choice.rs:1048,
   inside handle_select_card). What decides the arm is `indices.is_empty()` —
   the same "no index" signal as this C's `was_skip` — which the
   `n_indices > 0` test above already reads. `ch->allow_skip` is what keeps a
   MANDATORY empty SelectCard out, matching the `decline` rule derived at
   :5061-5062. See the note on the call site for the measurement. */
/* Is the deferred そうした場合 gate ARMED for this answer, ignoring the answer
   itself? This is Rust's `in_flight.deferred_conditional_gate == true`. */
static int choice_deferred_gate_armed(GameState *g, const RbChoice *ch, const AbilityEffect *cont)
{
    (void)cont;
    if (!g || !ch) return 0;
    if (!ch->allow_skip) return 0;              /* the arm is raised by an optional step */
    /* R5: Rust in_flight.deferred_conditional_gate lives in RbResolverState.in_flight. */
    RbResolverState *r = rb_cur_resolver(g);
    return (r && r->in_flight.deferred_conditional_gate) ? 1 : 0;
}

/* Consume the deferred gate exactly as Rust does (choice/mod.rs:375-389):
   `if in_flight.deferred_conditional_gate { in_flight.deferred_conditional_gate
   = false; if indices.is_empty() { pending_actions.clear() } }`. The FIRST
   answer disarms the arm whatever it was; only an EMPTY answer on that first
   consumption drops the remaining actions. Returns 1 when the tail must be
   dropped. */
int choice_deferred_conditional_gate(GameState *g, const RbChoice *ch,
                                            const AbilityEffect *cont, int n_indices)
{
    if (!choice_deferred_gate_armed(g, ch, cont)) return 0;
    /* Rust consumes the arm on the FIRST answer whether or not it is empty
       (choice/mod.rs:381). */
    { RbResolverState *r = rb_cur_resolver(g); if (r) r->in_flight.deferred_conditional_gate = 0; }
    int cur = g ? g->queue.cur : -1;
    RbQueueEntry *e = (g && cur >= 0 && cur < g->queue.n_entries)
                          ? &g->queue.entries[cur] : NULL;
    if (e) {
        /* Already disarmed by an earlier answer of this resolution (the
           any-number re-prompt case): a later empty answer must not drop. */
        if (e->deferred_gate_consumed) return 0;
        e->deferred_gate_consumed = 1;
    }
    return n_indices == 0;                     /* choice.rs:315 — only an EMPTY answer */
}

