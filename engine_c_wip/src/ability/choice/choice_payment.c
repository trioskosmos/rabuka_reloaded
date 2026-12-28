#include "rabuka_internal.h"
/* choice/choice_payment.c — pay/skip gate, hand-cost helper and reprompt
   builder helpers, split out of choice.c (Rust choice/payment.rs + gates). */

#include "choice_internal.h"

/* The committed hand-cost re-prompt is identified by the typed ChoiceRoute
   the producer stamps (RB_ROUTE_OPTIONAL_COST, the same route cost.c uses
   for its pay/skip and energy-cost prompts), not by sniffing the English
   description text. */

/* Does this cost node produce EXACTLY the hand SelectCard prompt `ch`?
   Mirrors the arm selection of pay_cost_move_cards (cost.c:450-676): a
   hand-sourced move_cards cost that is not a whole-hand discard, not a
   same-unit cost and not a bare self-discard opens
   SelectCard{zone:"hand", count: any_number ? 0 : count,
              allow_skip: is_optional || any_number}. `is_activation` is 0 on
   every path this fallback is consulted from, so the C's is_activation
   exclusion (cost.c:601) cannot apply. Sequential costs carry the hand leg as
   a child, so the search recurses exactly like Rust's own cost tree walk. */
static const AbilityEffect *choice_cost_hand_prompt_node(const AbilityEffect *c,
                                                         const RbChoice *ch,
                                                         int depth)
{
    if (!c || !ch || depth > 8) return NULL;
    for (int i = 0; i < c->n_child; i++) {
        const AbilityEffect *m =
            choice_cost_hand_prompt_node(c->child[i], ch, depth + 1);
        if (m) return m;
    }
    if (!rb_effect_source_str(c) || strcmp(rb_effect_source_str(c), "hand") != 0) return NULL;
    if (rbe_same_unit_name_bool(c)) return NULL;
    if (rbe_all_bool(c)) return NULL;
    int any_number = rbe_any_number_bool(c);
    int count = c->count > 0 ? c->count : 1;
    int skippable = (c->is_optional || any_number) ? 1 : 0;
    /* the prompt the cost opens for its first answer */
    if (ch->count == (any_number ? 0 : count) && ch->allow_skip == skippable) return c;
    /* the fixed-count re-prompt for the cards still owed (choice.rs:738-777
       reprompt_hand_cost, Rule 9.4.2.3: "no bail-out once committed", so it is
       never skippable whatever the cost's own optional-ness). It carries the
       REMAINDER, not the cost's own count, and the shared tag is what keeps an
       effect-level hand prompt with a coincidentally smaller count out. */
    if (!any_number && ch->allow_skip == 0 &&
        ch->count > 0 && ch->count <= count &&
        ch->route == RB_ROUTE_OPTIONAL_COST)
        return c;
    return NULL;
}

static int choice_cost_opens_hand_prompt(const AbilityEffect *c, const RbChoice *ch, int depth)
{
    return choice_cost_hand_prompt_node(c, ch, depth) != NULL;
}

/* ── The pay/skip gate is answered by OPTION INDEX, not by skipping ─────────
   Rust builds the prompt with emit_pay_skip_gate (resolver.rs:201-225):
   `Choice::SelectTarget { target: PAY_SKIP_TARGET, allow_skip, options }` —
   a two-option yes/no question. The answer is then read as a STRING by the
   handler, never as a sentinel:
     cost/handlers.rs:1373  `if selected == "skip_optional_cost" || selected == "0"`
     cost/handlers.rs:1641  `accepted = selected != "skip_optional_cost" && selected != "0"`
     choice.rs:3515         `let chose_yes = selected == "1" || selected == "yes"`
   so the NO option and an explicit skip are the same refusal, and the YES
   option is any other answer. A pay/skip prompt therefore has NO way to be
   "unanswered" that means "paid".

   The C reached the same verdict from the answer's INDEX NEGATIVITY
   (`was_skip = selected_idx < 0`), which reads option 0 — the printed 「no」 —
   as a payment. The prompt's target is the discriminator that is actually
   present in the C, and it is the same string the C's own pay/skip route at
   the top of this file already matches on. "draw:skip" is the C-only spelling
   draw.c:525 gives the same gate on the optional-draw path. */
static int choice_is_pay_skip_prompt(const RbChoice *ch)
{
    if (!ch || ch->kind != RB_CHOICE_SELECT_TARGET) return 0;
    const char *t = ch->target;
    if (!t[0]) return 0;
    return !strcmp(t, RB_PAY_SKIP_TARGET) ||
           strstr(t, "pay_optional") != NULL ||
           strstr(t, "skip_optional") != NULL ||
           strstr(t, "draw:skip") != NULL;
}

/* The ANSWER SHAPE of a pay/skip gate, per the three Rust lines above.
   Returns 1 = the optional action was PAID, 0 = it was DECLINED, and
   -1 = this prompt is not a pay/skip gate at all (caller keeps its own
   skip/pay reading). */
int choice_pay_skip_answer(const RbChoice *ch, int selected_idx)
{
    if (!choice_is_pay_skip_prompt(ch)) return -1;
    /* No option picked == the 「skip」 answer == a refusal
       (cost/handlers.rs:1373 `selected == "skip_optional_cost"`). */
    if (selected_idx < 0) return 0;
    /* Option 0 is the printed 「no」: `selected == "0"`. Every other option
       is an acceptance, whatever its index (handlers.rs:1641 only rejects
       the literal "0" / "skip_optional_cost"). */
    return selected_idx == 0 ? 0 : 1;
}

/* ── POST_COST_GATE stop: drop the commands the ability had parked ──────────
   gates.rs:195-213 `optional_cost_skip_gate` stops resolution the moment the
   entry records `optional_cost_result == Some(false)`, so
   `run_ability_effect` (engine.rs:267-286) is never reached AND the
   remaining commands of that resolution are never resumed — in Rust they are
the entry's OWN `pending_actions` (queue.rs:532-536 `set_pending_actions`
    stores an owned Vec), which the stop simply leaves in place.

   The C parks the same remaining commands as raw pointers on the queue
   (queue.resume_parent / resume_child for the sibling effects, queue.deferred
   for the effect the producer published), so "never resumed" has to be spelled
   as "cleared": leaving them set would let a LATER prompt on the same queue
   run the abandoned ability's tail. Only ever called once the answer is known
   to be a refusal, so a NON-cost skip — which legitimately needs its
   continuation — is untouched. */
static void choice_stop_decline_drop_continuation(GameState *g)
{
    if (!g) return;
    rb_resolver_set_deferred_eff(g, NULL);
    /* Rust skip_optional_cost (handlers.rs:2184) `entry.pending_actions.clear()`:
       now that sequential/wrapper tails live ONLY in entry.pending_actions (the
       raw resume_parent slot is deleted), the stop must clear those owned
       clones or choice_resume_tail's single-runner drain would replay them. */
    for (int pass = 0; pass < 2; pass++) {
        int idx = (pass == 0) ? g->queue.cur : g->queue.choice_entry;
        if (idx >= 0 && idx < g->queue.n_entries) {
            RbQueueEntry *e = &g->queue.entries[idx];
            for (int k = 0; k < e->pending_actions_n; k++) {
                rb_effect_free(e->pending_actions[k]);
                e->pending_actions[k] = NULL;
            }
            e->pending_actions_n = 0;
        }
    }
}

/* Record a pay/skip DECLINE on the ability's queue entry, exactly as
   cost/handlers.rs:1373-1392 does, and answer the question the C's
   choice_declined_cost_stop cannot: that helper deliberately refuses a
   SelectCard answer once `effect_started` is set (choice.rs:985-1034 only
   treats a SelectCard as a COST answer before the effect runs), but a
   SelectTarget pay/skip gate is the effect's OWN gate and is read by
   optional_cost_skip_gate with no such condition — gates.rs:200-203 tests
   only `optional_cost_result == Some(false)`. */
void choice_record_pay_skip_decline(GameState *g)
{
    if (!g) return;
    int cur = g->queue.cur;
    if (cur < 0 || cur >= g->queue.n_entries) return;
    RbQueueEntry *e = &g->queue.entries[cur];
    if (e->card_id < 0) return;
    e->cost_paid = 1;              /* handlers.rs:1377 */
    e->optional_cost_result = 0;   /* handlers.rs:1386 — the gate's input */
    e->effect_started = 1;         /* gates.rs:206-207 — the gate's stop marker */
    /* handlers.rs:1390 `entry.pending_actions.clear()`: the alternative_effect
       branch there is the 「unless you pay」 shape, which has no C counterpart
       on this path, so dropping the parked continuation is the whole of it. */
    choice_stop_decline_drop_continuation(g);
}

/* Rust reacher (engine/src/turn/triggers.rs:119-129) hands the 登場 trigger to
   trigger_auto_ability, which pushes a queue entry — so on the Rust side
   gs.entry_cost() (core/game_state/abilities.rs:2295) ALWAYS has an entry and
   handle_select_card can route on `gs.entry_cost().is_some() && !effect_started`
   (choice.rs:985-1034). The C port's inline 登場 loop (engine.c:1100-1150)
   deliberately resolves the debut ability WITHOUT pushing one, so entry_cost()
   has nothing to read there and the pick fell through to the generic
   hand-SELECTION arm: the cost card was never moved to the waitroom.

   Reconstruct the entry the loop skipped. The loop publishes the ability's
   EFFECT as the choice's continuation and the card as rb_resolver_resume_host(g)
   (engine.c:1118-1121), so the ability being resolved is the 登場/バトンタッチ
   ability of resume_host — the same ability index the reacher would have
   queued. Require that the pending choice is a hand SelectCard that this
   ability's COST opened, so the ability's own EFFECT-level hand prompt on the
   same card is never mistaken for the cost. */
static int choice_debut_cost_action(GameState *g, const RbChoice *ch, char *out_act, int outlen)
{
    int host = rb_resolver_resume_host(g);
    if (host < 0 || !ch) return 0;
    if (ch->kind != RB_CHOICE_SELECT_CARD) return 0;
    if (!ch->zone[0] || strcmp(ch->zone, "hand") != 0) return 0;
    int n = rb_card_num_abilities((uint32_t)host);
    for (int i = 0; i < n; i++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)host, i, &ab)) continue;
        int is_debut = ab.triggers && (strstr(ab.triggers, "登場") ||
                                       strstr(ab.triggers, "バトンタッチ"));
        if (is_debut && ab.cost && choice_cost_opens_hand_prompt(ab.cost, ch, 0)) {
            if (out_act && outlen > 0) {
                const char *a = rb_effect_action_str(ab.cost) ? rb_effect_action_str(ab.cost) : "";
                strncpy(out_act, a, outlen - 1); out_act[outlen - 1] = '\0';
            }
            rb_free_ability(&ab);
            return 1;
        }
        rb_free_ability(&ab);
    }
    return 0;
}

/* The hand-cost DESTINATION, read from the cost node itself.
   Rust: payment.rs:24-33 discard_hand_cost_selection --
       let dest_zone = ZoneId::from_str(destination.unwrap_or("discard"))...
   The C hardcoded "waitroom" at both hand-cost answer sites, so
   PL!S-cl1-006-CL's 「手札を1枚デッキの一番下に置いてもよい」 still removed the
   card from the hand but paid it into the 控え室 instead of the deck bottom.
   Resolved from the same two places the cost ACTION lookup covers: the queued
   entry's own cost, then the inline 登場 resolution's reconstructed ability
   (choice_debut_cost_action). Default 控え室 == C "waitroom". */
void choice_hand_cost_destination(GameState *g, const RbChoice *ch,
                                         char *out, int outlen)
{
    if (!out || outlen <= 0) return;
    out[0] = '\0';
    if (!g || !ch) goto dflt;
    {
        int cur = g->queue.cur;
        if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
            RbQueueEntry *e = &g->queue.entries[cur];
            if (e->card_id >= 0) {
                Ability ab;
                if (rb_decode_card_ability((uint32_t)e->card_id, e->ability_idx, &ab)) {
                    const AbilityEffect *m = choice_cost_hand_prompt_node(ab.cost, ch, 0);
                    if (m) {
                        const char *d = (rb_effect_dest_str(m) && rb_effect_dest_str(m)[0])
                                            ? rb_effect_dest_str(m) : "waitroom";
                        strncpy(out, d, (size_t)outlen - 1);
                        out[outlen - 1] = '\0';
                    }
                    rb_free_ability(&ab);
                }
            }
        }
    }
    Ability *ka = rb_resolver_activation(g);
    if (!out[0] && rb_resolver_resume_host(g) >= 0 && ka && ka->cost) {
        const AbilityEffect *m = choice_cost_hand_prompt_node(ka->cost, ch, 0);
        if (m) {
            const char *d = (rb_effect_dest_str(m) && rb_effect_dest_str(m)[0])
                                ? rb_effect_dest_str(m) : "waitroom";
            strncpy(out, d, (size_t)outlen - 1);
            out[outlen - 1] = '\0';
        }
    }
    if (!out[0] && rb_resolver_resume_host(g) >= 0) {
        int host = rb_resolver_resume_host(g);
        int n = rb_card_num_abilities((uint32_t)host);
        for (int i = 0; i < n && !out[0]; i++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)host, i, &ab)) continue;
            int is_debut = ab.triggers && (strstr(ab.triggers, "登場") ||
                                           strstr(ab.triggers, "バトンタッチ"));
            if (is_debut && ab.cost) {
                const AbilityEffect *m = choice_cost_hand_prompt_node(ab.cost, ch, 0);
                if (m) {
                    const char *d = (rb_effect_dest_str(m) && rb_effect_dest_str(m)[0])
                                        ? rb_effect_dest_str(m) : "waitroom";
                    strncpy(out, d, (size_t)outlen - 1);
                    out[outlen - 1] = '\0';
                }
            }
            rb_free_ability(&ab);
        }
    }
dflt:
    if (!out[0]) {
        strncpy(out, "waitroom", (size_t)outlen - 1);
        out[outlen - 1] = '\0';
    }
}

/* Mirror Rust GameState::entry_cost() — the cost AbilityEffect of the ability
    currently being resolved (queue.entries[cur]). Copies the cost action into
    out_act (e.g. "discard"/"reveal"/"pay_energy") and returns 1 if a cost exists.
    `ch` is the choice being answered; it is the current pending choice except
    in the resume epilogue, which answers it after rb_clear_pending_choice.
    *out_from_debut reports the reconstructed (no queue entry) resolution. */
int rb_queue_cost_action_for_choice(GameState *g, const RbChoice *ch,
                                           char *out_act, int outlen,
                                           int *out_from_debut)
{
    if (out_act && outlen > 0) out_act[0] = '\0';
    if (out_from_debut) *out_from_debut = 0;
    if (!g) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        if (e->card_id >= 0) {
            Ability ab;
            if (rb_decode_card_ability((uint32_t)e->card_id, e->ability_idx, &ab)) {
                /* A prompt raised during the EFFECT phase (effect_started)
                   is not a cost prompt even though the ability has a cost:
                   the cost was already settled. Treating it as a cost prompt
                   re-ran the effect from the declined prompt instead of
                   dropping it (hanamaru optional stage pick). */
                int has = (ab.cost != NULL) && !e->effect_started;
                if (has && out_act && outlen > 0) {
                    const char *a = rb_effect_action_str(ab.cost) ? rb_effect_action_str(ab.cost) : "";
                    strncpy(out_act, a, outlen - 1); out_act[outlen - 1] = '\0';
                }
                /* DEFECT (alias class). This decodes the WHOLE card ability
                 * only to read `ab.cost->action` into out_act (copied by
                 * strncpy above, so out_act is already safe), then frees it --
                 * while `g->queue.resume_parent` can still point INTO
                 * ab.effect. The alias probe measures this exact free
                 * (FREED_VIA=rb_free_ability.effect) firing on slot
                 * queue.resume_parent, slot_value == freed_root, in
                 * parity_integration_extra and parity_cost_and_effect.

                 * THE FIX is the landed deferral protocol, not an owning
                 * clone: hand the decoded pair to the resolver's owned trees
                 * while a prompt is open and let rb_resolver_state_free and
                 * the choice tail release it. Same shape as ability_queue.c's
                 * drain and pca_resolve_entry. The `!rb_resolver_activation_valid`
                 * guard keeps the single-owner contract: when the slot is
                 * already taken the tree is left detached rather than
                 * double-owned. */
                if (rb_has_pending_choice(g) && !rb_resolver_activation_valid(g)) {
                    rb_resolver_publish_activation(g, &ab);
                    memset(&ab, 0, sizeof(ab));   /* transfer was total */
                }
                rb_free_ability(&ab);   /* frees nothing when transferred */
                if (has) return 1;
            }
        }
    }
    /* Inline activation (rb_activate_card_ex) resolves the cost+effect wrapper
       without pushing a queue entry, exactly like the inline 登場 loop. Rust's
       handle_select_card routes a hand cost on `gs.entry_cost().is_some()`
       (choice/select_card.rs) and every Rust resolution owns an entry, so the
       C must reconstruct the cost node from the activation keepalive or the
       cost prompt falls through to plain effect selection: PR-004's discard-2
       cost was held as a selection and never moved card-by-card. */
    {
        int cur = g->queue.cur;
        int eff_started = (cur >= 0 && cur < g->queue.n_entries)
                              ? g->queue.entries[cur].effect_started : 0;
        Ability *ka = rb_resolver_activation(g);
        if (!eff_started && ka && ka->cost &&
            ch && ch->kind == RB_CHOICE_SELECT_CARD && ch->zone[0] &&
            !strcmp(ch->zone, "hand") &&
            choice_cost_opens_hand_prompt(ka->cost, ch, 0)) {
            if (out_act && outlen > 0) {
                const char *a = rb_effect_action_str(ka->cost);
                strncpy(out_act, a ? a : "", outlen - 1);
                out_act[outlen - 1] = '\0';
            }
            return 1;
        }
    }
    int from_debut = choice_debut_cost_action(g, ch, out_act, outlen);
    if (out_from_debut) *out_from_debut = from_debut;
    return from_debut;
}

int rb_queue_current_cost_action(GameState *g, char *out_act, int outlen)
{
    return rb_queue_cost_action_for_choice(g, g && g->queue.has_pending ? &g->queue.pending : NULL,
                                          out_act, outlen, NULL);
}

/* helper: build a reprompt SelectCard pending choice (mirrors Rust build_reprompt) */
void choice_build_reprompt(GameState *g, int actor, const char *zone, int remaining,
                                   const char *en, const char *ja, int allow_skip,
                                   const int *filtered, int n_filtered) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
    if (!ch_heap) return;
#define ch (*ch_heap)
#else
    RbChoice ch;
#endif
    memset(&ch, 0, sizeof(ch));
    ch.kind = RB_CHOICE_SELECT_CARD;
    strncpy(ch.zone, zone ? zone : "hand", sizeof(ch.zone)-1);
    /* A reprompt belongs to the same answered prompt: preserve its target
       player (Rust build_reprompt clones the Choice context). Losing it made
       the opponent arm of discard_until_count re-read the activator's hand. */
    if (g->queue.has_pending) {
        RbChoice *old = &g->queue.pending;
        if (old->target_player_id[0])
            strncpy(ch.target_player_id, old->target_player_id,
                    sizeof(ch.target_player_id) - 1);
        /* Rust build_reprompt (choice.rs:1168-1190) carries the whole
           SelectionContext: card_type, cost_limit/op, cost_total/op, group and
           characters. The C used to drop them here, so after a partial
           any_number hand cost the re-prompt lost the character/type filter
           even when its candidate list was computed correctly. */
        if (old->card_type[0])
            strncpy(ch.card_type, old->card_type, sizeof(ch.card_type) - 1);
        if (old->filter_group[0])
            strncpy(ch.filter_group, old->filter_group, sizeof(ch.filter_group) - 1);
        if (old->cost_limit_op[0] || old->cost_limit > 0) {
            ch.cost_limit = old->cost_limit;
            if (old->cost_limit_op[0])
                strncpy(ch.cost_limit_op, old->cost_limit_op,
                        sizeof(ch.cost_limit_op) - 1);
        }
        if (old->cost_total_op[0] || old->cost_total > 0) {
            ch.cost_total = old->cost_total;
            if (old->cost_total_op[0])
                strncpy(ch.cost_total_op, old->cost_total_op,
                        sizeof(ch.cost_total_op) - 1);
        }
        if (old->n_characters > 0) {
            int nc = old->n_characters > 16 ? 16 : old->n_characters;
            for (int i = 0; i < nc; i++)
                memcpy(ch.characters[i], old->characters[i],
                       sizeof(ch.characters[i]));
            ch.n_characters = nc;
        }
    }
    ch.count = remaining > 0 ? remaining : 0;
    ch.allow_skip = allow_skip;
    /* The any_number cost cap is prompt-carried (RbChoice.max_count): a
       re-prompt must keep it or the next answer loses the cap and re-asks
       forever (payment.rs:311-316). */
    ch.max_count = g->queue.pending.max_count;
    strncpy(ch.description, en ? en : "", sizeof(ch.description)-1);
    ch.route = RB_ROUTE_SELECT_CARDS;
    /* Rust build_reprompt (choice.rs:1168-1190) passes the caller's `fi` — the
       still-legal candidate indices — straight into Choice.filtered_indices, and
       map_choice_index (choice.rs:840-843) resolves an answer through it.
       Dropping it, as this used to with `(void)filtered`, re-offers the whole
       zone on the re-prompt: a card the filter already rejected, or one already
       picked on an earlier round, is offered again and answered again, which is
       an any_number loop that never terminates. */
    if (filtered && n_filtered > 0) {
        int n = n_filtered > RB_MAX_ZONE ? RB_MAX_ZONE : n_filtered;
        for (int i = 0; i < n; i++) ch.filtered_indices[i] = filtered[i];
        ch.n_filtered_indices = n;
    }
    (void)ja;
    ch.actor = actor;
    g->queue.pending = ch;
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
}

int map_choice_index(const RbChoice *choice, int index)
{
    if (!choice || index < 0) return index;
    if (choice->n_filtered_indices > 0 && index < choice->n_filtered_indices)
        return choice->filtered_indices[index];
    return index;
}

/* stage_discard.rs:121-159 -- the any_number re-prompt after an under-member
   pick. Once `idx` has been moved out of the under bag, the still-eligible
   remaining under indices are offered again ("Select more energy cards (or
   skip to finish)"), so an any-number prompt can move ALL of them. Without
   this a count==0 prompt moved exactly one card per answer and the rest were
   stranded (parity_under_member awakening_move_all_energy: 1 of 2 moved).
   Returns 1 when a re-prompt was issued (caller returns early, like Rust's
   Ok(true)); 0 when the selection is finished. */
int under_member_reprompt(GameState *g, int actor, int scoped_host)
{
    int gate = (g && g->queue.pending.count == 0 && g->queue.pending.allow_skip);
    if (!gate) {
        if (g) RB_DEBUG_LOG( "[UNDER_REPROMPT] declined count=%d allow_skip=%d\n",
                      g->queue.pending.count, g->queue.pending.allow_skip);
        return 0;
    }
    char tgt[sizeof(g->queue.pending.target_player_id)];
    strncpy(tgt, g->queue.pending.target_player_id, sizeof(tgt) - 1);
    tgt[sizeof(tgt) - 1] = '\0';
    int remaining[RB_MAX_ZONE];
    int nr = 0, gi = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int hosted = (scoped_host < 0 || g->p[actor].stage[i] == scoped_host);
        for (int j = 0; j < g->p[actor].under_cards[i].n; j++, gi++)
            if (hosted && stage_choice_accepts(g, g->p[actor].under_cards[i].cards[j])
                && nr < RB_MAX_ZONE)
                remaining[nr++] = gi;
    }
    if (nr == 0) return 0;
    choice_build_reprompt(g, actor, "under_member", 0,
                          "Select more energy cards (or skip to finish)",
                          "エネルギーカードをさらに選択（スキップで終了）", 1,
                          remaining, nr);
    /* Rust's re-prompt hard-codes card_type energy_card and carries tgt. */
    strncpy(g->queue.pending.card_type, "energy_card", sizeof(g->queue.pending.card_type) - 1);
    if (tgt[0])
        strncpy(g->queue.pending.target_player_id, tgt,
                sizeof(g->queue.pending.target_player_id) - 1);
    return 1;
}

/* stage_discard.rs:92-204 `handle_under_member_zone` — the shared
   under-member answer handler. Both the M=1 and M>1 dispatchers funnel here so
   the shared rules cannot drift:
     - map/filter the answer through the prompt's offered set;
     - the FIRST allowed pick fixes the host member, and every remaining pick
       not under the same host is rejected/scoped out (Rust `scoped_indices`);
     - validate every card against the choice filter before moving;
     - `move_from_under_member` moves the whole scoped batch (accumulating
       `last_under_move_host_ids` across any_number rounds);
     - accumulate `selection.moved_cards` and `recently_moved`;
     - any_number (`count==0 && allow_skip`) re-prompts only with what is left
       under that host and matching the filter.
   Returns 1 when a re-prompt was issued. */
int choice_under_member_apply(RbAbilityResolver *self, GameState *g, int actor,
                              const int *picked, int n_picked)
{
    if (!g) return 0;
    RbPlayer *P = &g->p[actor];
    const RbChoice *ch = &g->queue.pending;
    int slot_of[RB_MAX_ZONE];
    int flat_cid[RB_MAX_ZONE];
    int nflat = 0;
    for (int si = 0; si < RB_STAGE_SIZE; si++)
        for (int j = 0; j < P->under_cards[si].n && nflat < RB_MAX_ZONE; j++) {
            slot_of[nflat] = si;
            flat_cid[nflat] = P->under_cards[si].cards[j];
            nflat++;
        }
    int allowed[RB_MAX_ZONE];
    int na = 0;
    for (int i = 0; i < n_picked; i++) {
        int idx = picked[i];
        if (idx < 0 || idx >= nflat) continue;
        if (ch->n_filtered_indices > 0) {
            int offered = 0;
            for (int j = 0; j < ch->n_filtered_indices; j++)
                if (ch->filtered_indices[j] == idx) { offered = 1; break; }
            if (!offered) continue;
        }
        allowed[na++] = idx;
    }
    int scoped_host = -1;
    if (na > 0) {
        int first_slot = slot_of[allowed[0]];
        int w = 0;
        for (int i = 0; i < na; i++)
            if (slot_of[allowed[i]] == first_slot) allowed[w++] = allowed[i];
        na = w;
        scoped_host = P->stage[first_slot];
    }
    int valid = 1;
    for (int i = 0; i < na; i++)
        if (!stage_choice_accepts(g, flat_cid[allowed[i]])) { valid = 0; break; }
    const char *dst = rb_entry_destination(g);
    if (!dst || !*dst)
        dst = rb_resolver_move_destination(g)[0]
                  ? rb_resolver_move_destination(g) : "energy_deck";
    const char *tgt = ch->target_player_id[0] ? ch->target_player_id : "self";
    int moved_cids[RB_MAX_ZONE];
    int nm = 0;
    if (valid && na > 0) {
        for (int i = 0; i < na; i++) moved_cids[i] = flat_cid[allowed[i]];
        int rc = rb_move_from_under_member(g, actor, allowed, na, NULL, dst, tgt);
        if (rc > 0) nm = rc < na ? rc : na;
    }
    for (int i = 0; i < nm; i++) {
        if (self && self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
            self->moved_cards[self->n_moved_cards++] = moved_cids[i];
        if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
            g->recently_moved[g->n_recently_moved++] = moved_cids[i];
    }
    if (n_picked > 0 && g->queue.pending.count == 0 && g->queue.pending.allow_skip)
        if (under_member_reprompt(g, actor, scoped_host)) return 1;
    return 0;
}

/* ── choice_is_reveal_prompt — the reveal arm's gate (choice.rs:981) ────────
   Rust enters handle_reveal_selection from the Choice's OWN is_reveal flag
   (`if ctx.is_reveal && Zone::from_str(zone) == Some(Zone::Hand)`), and ctx
   is filled from the prompt the producer parked — see look.rs:272
   offer_reveal_choice `.is_reveal(true)`, mirrored by
   rb_effect_reveal (src/ability/effects/look.c:668) and by rb_look_and_select
   (look.c:938).  Re-deriving the fact from `strstr(target,"reveal")` /
   `strstr(zone,"reveal")` misses every one of those prompts: the reveal arm's
   prompt has zone="hand" and an empty target (the reveal-ness is not in the
   TEXT), so Umi's 登场 reveal over a hand wider than `count` silently took
   the hand-selection arm, never recorded the cards and never decremented the
   re-prompt count.

   Rule 4.11.2: the hand is a hidden zone -- only its owner may freely inspect
   it -- so a hand choice is a reveal only when the flag says the cards are
   being shown, never merely because the zone is the hand.

   The substring test survives only as choice_reveal_is_legacy_text, for the
   producers that still spell reveal semantics into target/zone. */
int choice_is_reveal_prompt(const RbChoice *ch)
{
    if (!ch) return 0;
    const char *zone = (ch->zone[0]) ? ch->zone : "hand";
    return ch->is_reveal && !strcmp(zone, "hand");
}

/* Legacy fallback: a SelectCard that announces reveal-ness through its target
   or zone strings instead of the flag.  Audited producers of a SelectCard:
     * rb_effect_reveal        (look.c:663-671)   -> sets is_reveal  [FLAG]
     * rb_look_and_select      (look.c:911-938)   -> sets is_reveal  [FLAG],
       but its prompt is zone="looked_at", so choice.rs:981's Hand gate keeps
       it out of the reveal arm exactly as the substring test did.
     * cost reveal prompts     (cost.c:1097-1112) -> no flag; routed by
       is_cost_reveal (the entry's cost action), not by this test.
     * the reveal-cost re-prompts this file builds (handle_entry_cost_reveal)
       carry target="reveal" with no flag; nothing reaches them today, and the
       substring is what would keep them on the reveal path if it did.
     * a revealed_cards-zone prompt matches strstr(zone,"reveal"); the flag test
       deliberately does not capture it, and neither did Rust.
   The substring is therefore kept for the string-carrying prompts only, so the
   flag fix cannot reroute them. */
int choice_reveal_is_legacy_text(const RbChoice *ch)
{
    if (!ch) return 0;
    const char *zone = ch->zone[0] ? ch->zone : "hand";
    const char *target = ch->target[0] ? ch->target : NULL;
    /* "revealed_cards" is NOT a reveal prompt: it is the normal SelectCard over
       the yell pool, answered by handle_select_card (Rust's reveal handler is
       gated to zone Hand). Treating it as one re-pushed the picked card into
       revealed_cards and never removed it (parity_score_per_card2 Q253 case 2:
       Kanan took the only revealed live, GALAXY still counted it). */
    return (target && strstr(target, "reveal")) ||
           (zone && strstr(zone, "reveal") && strcmp(zone, "revealed_cards") != 0);
}

/* ── SelectCard answered with MORE THAN ONE index ───────────────────────────
   Rust hands the WHOLE selection to the handler: result_handlers.rs:41-65
   copies `indices.to_vec()` into SelectionContext and choice.rs:1167 does
   `let mapped_indices = ctx.mfi(&ctx.indices)` — every named card travels
   through the same call. The C handlers take a single `const char *selected`
   holding one index, so an answer naming N>1 cards could only ever apply
   indices[0] and then re-prompt for the remainder: a SelectCard cost/effect
   with count N could not be completed in one answer.

   This is the faithful multi-index port of the two hand arms of Rust
   handle_select_card:
     * the hand-COST arm        choice.rs:1020-1034 -> handle_hand_cost_payment
     * the hand-SELECTION arm   choice.rs:1057-1059 -> handle_hand_selection
   Returns 1 when it consumed the answer, 0 when the pending choice is not one
   of those arms so the caller can fall back to the single-index handler. A
   return of -1 mirrors Rust's Err(..) ("No cards selected from hand for
   required selection"), which the callers also return verbatim. */

/* ── declined-cost stop (moved out of choice.c, P2 step 11) ── */
int choice_declined_cost_stop(GameState *g, const RbChoice *ch)
{
    if (!g) return 0;
    if (choice_is_committed_cost_reprompt(ch)) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        /* choice.rs:985-1034 only treats a SelectCard answer as a COST answer
           while `!effect_started && gs.entry_cost().is_some()`: the effect cannot
           run before its cost resolves, so a skip that clears both is a cost
           refusal, and a skip taken after effect_started belongs to the effect. */
        if (e->card_id >= 0 && e->effect_started) return 0;
        /* Already paid into THIS energy any-number cost: the re-prompt stamps
           optional_cost_result = Some(true) on every payment (choice.c energy
           arm; payment.rs:403-405). An empty answer after that is the "done"
           answer, not a refusal -- Rust routes it to handle_any_number_skip,
           which only clears and resumes and never rewrites the verdict
           (result_handlers.rs:68-73). Overwriting it with Some(false) here ran
           the post-cost skip gate and dropped the ability's own effect
           (measured: natsumi_sunshine paid 8 of 8 and its modify_score never
           executed). Restricted to the ENERGY re-prompt: a hand-discard cost
           that was partially paid still refuses the rest on a skip
           (payment.rs:189-198 handles that case through n_resolution_moved). */
        if (e->optional_cost_result == 1 && ch && !strcmp(ch->zone, "energy"))
            return 0;
    }
    char act[48]; act[0] = '\0';
    if (!rb_queue_cost_action_for_choice(g, ch, act, sizeof(act), NULL)) return 0;
    /* payment.rs:189-198 -- an EMPTY answer to a cost re-ask AFTER cards were
       already moved for this cost is not a refusal: Rust marks the cost paid and
       records optional_cost_result = Some(true), so the effect still runs.
       Y3: discard one named copy, decline the rest, blade is granted. */
    if (rb_resolver_moved_count(g) > 0) {
        if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
            RbQueueEntry *e = &g->queue.entries[cur];
            e->cost_paid = 1;
            e->optional_cost_result = 1;
        }
        g->queue.last_optional_cost_result = 1;   /* paid */
        return 0;
    }
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        /* choice.rs:728-733: handle_hand_cost_payment records the refusal on
           the entry as cost_paid = true / optional_cost_result = false.
           NOT gated on card_id: an INLINE resolution (the 登場/起動 wrapper
           runs the cost with no entry card) still has an entry, and a
           conditional_on_optional step reads this latch back to pick its
           branch. Measured: Yoshiko PL!S-pb1-006-R's opponent discard skipped
           with the latch unwritten, so 「そうしなかった場合…ブレードを4つ得る」
           never ran (parity_target_player e2/e3/e5). */
        e->cost_paid = 1;
        e->optional_cost_result = 0;
        e->effect_started = 1;   /* gates.rs:210 -- the gate's stop marker */
    }
    /* Inline-path fallback latch (see RbAbilityQueue.last_optional_cost_result). */
    g->queue.last_optional_cost_result = 2;   /* declined */
    return 1;
}
