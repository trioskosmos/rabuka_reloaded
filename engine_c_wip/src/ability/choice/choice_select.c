#include "rabuka_internal.h"
/* choice/choice_select.c — SelectCard / hand selection handlers, split out of
   choice.c (Rust choice/select_card.rs + payment.rs). */

#include "choice_internal.h"

/* cost.c:2653 — shared sequential-cost epilogue (choice/mod.rs:189). */

static int choice_handle_hand_indices(RbAbilityResolver *self, GameState *g,
                                      const RbChoice *ch,
                                      const int *indices, int n_indices)
{
    if (!self || !g || !ch || !indices || n_indices <= 0) return 0;
    const char *zone = (ch->zone && ch->zone[0]) ? ch->zone : "hand";
    if (!rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) return 0;
    /* Reveal arm (choice.rs:981-991) and the C6 keep-N-shuffle-under phase
       keep their own bookkeeping in the single-index handlers; not ported. */
    if (ch->is_reveal) return 0;
    if (ch->target && ch->target[0] && strstr(ch->target, "reveal")) return 0;
    if (g->keep_shuffle_under_phase > 0) return 0;

    int actor = (ch->actor == 0 || ch->actor == 1) ? ch->actor
                                                   : choice_pending_seat(g, 0);
    int count = ch->count;
    int allow_skip = ch->allow_skip;
    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;
    char cost_act[48]; cost_act[0] = '\0';
    int has_cost = rb_queue_current_cost_action(g, cost_act, sizeof(cost_act));
    if (!effect_started && has_cost && !strcmp(cost_act, "reveal")) return 0;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return 0;
#else
    int ids[RB_MAX_ZONE];
#endif
    /* The hand the prompt is ABOUT. `saved_pending.target` names it ("opponent"
     * for PL!S-pb2-006-PP's 「相手は手札を2枚…」), and reading the ACTOR's hand
     * made every pick on an opponent's hand unmappable: n_picked stayed 0 and
     * the answer died as "required hand selection was empty".
     * Rule 4.11.2: the hand is a hidden zone -- only its owner may freely
     * inspect it -- so the seat the prompt names is the hand that is read. */
    int pick_pl = actor;
    if (choice_target_kind(rb_cstr(ch->target)) == RB_CTK_OPPONENT) pick_pl = actor ^ 1;
    int n_ids = rb_zone_cards(g, pick_pl, "hand", ids, RB_MAX_ZONE);
    /* ctx.mfi already applied by the caller; drop out-of-range and duplicate
       positions the way Rust's `.get(idx)` / `moved_cards.push` pair does. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, picked, RB_MAX_ZONE);
    if (!picked) return 0;
#else
    int picked[RB_MAX_ZONE];
#endif
    int n_picked = 0;
    for (int i = 0; i < n_indices; i++) {
        /* The answer is a position in the OFFERED set. Rust resolves it with
           ctx.mfi before paying (payment.rs:172 -> choice/mod.rs:62-66:
           `filtered_indices.get(i)`), and the cost producer now ships that
           table (cost.c, pending->filtered_indices). Without the map a
           「手札の『μ's』のカードを1枚」 cost accepted any raw hand position. */
        int idx = map_choice_index(ch, indices[i]);
        if (idx < 0 || idx >= n_ids) continue;
        int dup = 0;
        for (int j = 0; j < n_picked; j++) if (picked[j] == idx) { dup = 1; break; }
        if (dup) continue;
        if (n_picked < RB_MAX_ZONE) picked[n_picked++] = idx;
    }

    /* ── hand COST payment (choice.rs:683-743) ── */
    if (!effect_started && has_cost) {
        if (n_picked > 0 && cur >= 0) g->queue.entries[cur].optional_cost_result = 1;
        /* payment.rs:24-33 -- the destination is the COST NODE's, defaulting
           to the 控え室 ("waitroom" in C's zone spelling). */
        char cost_dst[32];
        choice_hand_cost_destination(g, ch, cost_dst, sizeof cost_dst);
        /* choice.rs:603-611 discard_hand_cost_selection lifts the cards out of
           the hand with util::move_cards(Hand -> destination); rb_choice_send_to_dst
           only pushes the destination copy. Remove ALL picks ONCE, highest index
           first so the remaining positions stay valid. The old loop ran
           `for k = n_picked-1 down to i` INSIDE the per-i loop, so a 2-card cost
           removed 3 cards (k=1,0 then k=1 again). */
        for (int k = n_picked - 1; k >= 0; k--)
            if (picked[k] >= 0 && picked[k] < g->p[actor].hand.n)
                rb_hand_remove_card(&g->p[actor], picked[k]);
        for (int i = 0; i < n_picked; i++) {
            int cid = ids[picked[i]];
            rb_choice_send_to_dst(g, actor, cid, cost_dst);
            /* moved_cards only — see the single-index arm's note on why a cost
               pick never belongs in selected_cards. */
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
            /* Rust records every cost move: record_card_movement sets
               cards_moved_this_turn (movement views read it) and the resolver's
               Selection.moved_cards. The C wrote the resolver-local list only,
               so a card paid as a cost was invisible to moved_this_turn and to
               the "cost already partly paid" verdict (payment.rs:189-198). */
            rb_moved_this_turn_set(g, cid);
            rb_resolver_moved_push(g, cid);
        }
        /* payment.rs:193/:361 `set_recently_moved_batch(
           self.selection.moved_cards.clone(), Some("hand"))` - the cost's
           moves REPLACE the batch (the played card's hand->stage move must not
           count toward a following per-unit "discard" clause). */
        g->n_recently_moved = 0;
        for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++)
            g->recently_moved[g->n_recently_moved++] = self->moved_cards[i];
        g->mods.last_cost_discard_count = self->n_moved_cards;
        for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++)
            g->mods.last_cost_moved_card_ids[i] = self->moved_cards[i];
        g->mods.n_last_cost_moved_card_ids = self->n_moved_cards;
        if (n_picked == 0) {
            /* choice.rs:718-736 — nothing moved: the cost is either already
               satisfied (committed) or explicitly skippable. */
            if (self->n_moved_cards > 0 || allow_skip) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = self->n_moved_cards > 0 ? 1 : 0;
                }
            }
            rb_resolver_clear_choice_state_and_resume(self);
            return 1;
        }
        if (cur >= 0) g->queue.entries[cur].cost_paid = 1;
        /* Rule 9.4.2.3 — a fixed-count cost must be paid in full. */
        if (count > 0 && self->n_moved_cards < count) {
            int remaining = count - self->n_moved_cards;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 80);
            RB_TIGHT_HEAP_ARRAY(char, ja, 80);
            if (!en || !ja) return 1;
#else
            char en[80]; char ja[80];
#endif
            snprintf(en, 80, "Select %d more card(s) from hand for cost", remaining);
            snprintf(ja, 80, "コストとして手札からさらに%d枚選択", remaining);
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0, NULL, 0);
            g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
            return 1;
        }
        if (count == 0 && allow_skip) {
            /* payment.rs:309-331: the any_number re-prompt is capped by the
               cost's printed count. The single-index arm below already reads
               pending.max_count; this multi-index arm did not, so an up-to-2
               cost that paid both cards in one answer asked for a third pick
               (bp5-003 kanan_discard_two: PD SelectCard:0 instead of resolve).
               Rust also re-prompts when the hand is EMPTY (fi=None, fallback
               copy), so this arm must not gate on hand.n > 0. */
            int cost_max_cap = g->queue.pending.max_count > 0
                                   ? g->queue.pending.max_count : 0x7fffffff;
            if (rb_resolver_moved_count(g) < cost_max_cap) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                RB_TIGHT_HEAP_ARRAY(char, ja, 80);
                if (!en || !ja) return 1;
#else
                char en[80]; char ja[80];
#endif
                /* payment.rs:317-325 `available_idxs`: still-legal positions
                   in the POST-MOVE hand filtered by the choice's own filter. */
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, avail, RB_MAX_ZONE);
                if (!avail) return 1;
#else
                int avail[RB_MAX_ZONE];
#endif
                int avail_n = 0;
                int now_n = rb_zone_cards(g, pick_pl, "hand", ids, RB_MAX_ZONE);
                for (int i = 0; i < now_n && avail_n < RB_MAX_ZONE; i++) {
                    if (choice_discard_pick_legal(ch, ids[i])) avail[avail_n++] = i;
                }
                if (avail_n > 0) {
                    snprintf(en, 80, "Select more card(s) from hand for cost (or skip to finish)");
                    snprintf(ja, 80, "コストとして手札からさらに選択（スキップで終了）");
                } else {
                    snprintf(en, 80, "No more matching cards in hand (skip to finish)");
                    snprintf(ja, 80, "手札に一致するカードがありません（スキップで終了）");
                }
                choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, avail, avail_n);
                return 1;
            }
        }
        rb_pay_deferred_costs(g, actor, NULL);
        rb_resolver_clear_choice_state_and_resume(self);
        return 1;
    }

    /* ── hand SELECTION (choice.rs:1289-1502) ── */
    /* Rule 9.6.3.1: when a number to choose is specified, that many must be
       chosen when possible -- a mandatory prompt answered with nothing is an
       error (Rust's Err), not a zero-card selection. */
    if (n_picked == 0 && !allow_skip && count > 0) return -1;
    if (n_picked > 0 || allow_skip) {
        if (n_picked > 0 && count > 0 && n_picked < count) {
            /* Partial answer: record the picks and re-offer for the rest
               (choice.rs:1290-1368). Rule 9.6.3.1: the remainder is still
               owed, so the prompt is re-offered rather than finalized. */
            for (int i = 0; i < n_picked; i++) {
                int cid = ids[picked[i]];
                int exists = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { exists = 1; break; }
                if (!exists && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cid;
            }
            int remaining = count - n_picked;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 80);
            RB_TIGHT_HEAP_ARRAY(char, ja, 80);
            if (!en || !ja) return 1;
#else
            char en[80]; char ja[80];
#endif
            snprintf(en, 80, "Select %d more card(s) from hand", remaining);
            snprintf(ja, 80, "手札からさらに%d枚選択", remaining);
            /* choice.rs:1334-1347 `fi`: the candidates are the hand positions NOT
               already picked on earlier rounds, or the same card is offered and
               picked twice. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, avail, RB_MAX_ZONE);
            if (!avail) return 1;
#else
            int avail[RB_MAX_ZONE];
#endif
            int avail_n = 0;
            for (int i = 0; i < n_ids; i++) {
                /* select_card.rs:458-489 builds all_hand_idxs BEFORE inserting
                   this answer's picks into selection.cards: the positions just
                   answered are excluded by INDEX, previous picks by card id.
                   The C inserted first and excluded by card id, so two copies
                   of one card id in hand lost every positional duplicate
                   (chisato draw2/discard2 answered hand[0] and lost hand[1],
                   PF 2,3 instead of 1,2,3). */
                int in_picked = 0;
                for (int j = 0; j < n_picked; j++)
                    if (picked[j] == i) { in_picked = 1; break; }
                if (in_picked) continue;
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == ids[i]) { dup = 1; break; }
                if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
            }
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0, avail, avail_n);
            return 1;
        }
        if (n_picked > 0 && count == 0 && allow_skip) {
            /* any_number batch: apply it, then re-offer with skip
               (choice.rs:1369-1430). */
            const char *ch_chars[16]; int n_ch_chars = choice_characters_arg(ch, ch_chars, 16);
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", picked, n_picked,
                (ch->card_type && ch->card_type[0]) ? ch->card_type : NULL, choice_prompt_cost_limit(ch),
                (ch->cost_limit_op && ch->cost_limit_op[0]) ? ch->cost_limit_op : NULL, choice_prompt_cost_total(ch),
                (ch->cost_total_op && ch->cost_total_op[0]) ? ch->cost_total_op : NULL,
                (ch->filter_group && ch->filter_group[0]) ? ch->filter_group : NULL,
                n_ch_chars ? ch_chars : NULL, n_ch_chars,
                (ch->target_player_id && ch->target_player_id[0]) ? ch->target_player_id : NULL);
            if (rb_has_pending_choice(g)) return 1;   /* a sub-choice took over */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 96);
            RB_TIGHT_HEAP_ARRAY(char, ja, 96);
            if (!en || !ja) return 1;
#else
            char en[96]; char ja[96];
#endif
            snprintf(en, 96, "Select more card(s) from hand (or skip to finish)");
            snprintf(ja, 96, "手札からさらに選択（スキップで終了）");
            /* select_card.rs:1409-1420 `fi`: the still-legal positions in the
               POST-MOVE hand, not the pre-move `ids[]` snapshot. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, avail, RB_MAX_ZONE);
            if (!avail) return 1;
#else
            int avail[RB_MAX_ZONE];
#endif
            int avail_n = 0;
            int now_n = rb_zone_cards(g, pick_pl, "hand", ids, RB_MAX_ZONE);
            for (int i = 0; i < now_n; i++) {
                int cid = ids[i];
                if (!choice_discard_pick_legal(ch, cid)) continue;
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { dup = 1; break; }
                if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
            }
            choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, avail, avail_n);
            return 1;
        }
        if (n_picked > 0) {
            /* Complete answer (choice.rs:1431-1486): Rust executes the
               selection through execute_selected_cards_from_zone, which is
               where the zone move happens, then drops selected_cards unless
               the effect consumes them. */
            const char *ch_chars[16]; int n_ch_chars = choice_characters_arg(ch, ch_chars, 16);
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", picked, n_picked,
                (ch->card_type && ch->card_type[0]) ? ch->card_type : NULL, choice_prompt_cost_limit(ch),
                (ch->cost_limit_op && ch->cost_limit_op[0]) ? ch->cost_limit_op : NULL, choice_prompt_cost_total(ch),
                (ch->cost_total_op && ch->cost_total_op[0]) ? ch->cost_total_op : NULL,
                (ch->filter_group && ch->filter_group[0]) ? ch->filter_group : NULL,
                n_ch_chars ? ch_chars : NULL, n_ch_chars,
                (ch->target_player_id && ch->target_player_id[0]) ? ch->target_player_id : NULL);
            self->n_selected_cards = 0;
        }
    }
    if (allow_skip) {
        int cur2 = g->queue.cur;
        if (cur2 >= 0 && cur2 < g->queue.n_entries) {
            g->queue.entries[cur2].optional_cost_result =
                (n_picked > 0 || self->n_moved_cards > 0) ? 1 : 0;
            if (n_picked == 0 && count > 0 && self->n_moved_cards == 0) {
                int is_opp = (ch->target_player_id && ch->target_player_id[0] &&
                              strstr(ch->target_player_id, "opponent"));
                if (!is_opp) rb_queue_take_pending_actions(g);
            }
        }
    }
    rb_resolver_handle_selection_epilogue(self, g);
    return 1;
}

/* Defined in choice/choice_discard.c, declared in choice_internal.h. */

/* ── Resolve a whole answer to card IDs, in ONE pass over the zone ──────────
   Rust collects the card for every index of `mapped_indices` BEFORE it mutates
   anything (`handle_discard_selection` choice.rs:2338-2355 snapshots
   `waitroom_cards` then indexes it once per answer index; `util::
   resolve_indices_to_ids` is the same shape). Resolving index i+1 after
   index i's removal has already shifted the zone would read the wrong card, so
   the snapshot is taken here, once, and every arm below mutates from it. */
static int choice_resolve_zone_ids(GameState *g, int actor, const char *zone,
                                   const int *sel, int n_sel,
                                   int *out, int max_out)
{
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
    int m = 0;
    for (int i = 0; i < n_sel && m < max_out; i++) {
        int idx = sel[i];
        if (idx >= 0 && idx < n) out[m++] = ids[idx];
    }
    return m;
}

/* ── SelectCard answered with N > 1 indices, for ANY zone ───────────────────
   Rust hands the WHOLE answer to the zone handler and every arm of
   `handle_select_card` acts on the whole `indices` vec at once:
     * hand      choice.rs:1204  `let mapped_indices = ctx.mfi(&ctx.indices)`
     * deck      choice.rs:1098-1110 execute_selected_cards_from_zone(indices)
     * discard   choice.rs:2338 / :2465 / :2599 (mapped_indices throughout)
     * energy    choice.rs:938   `let count_paid = indices.len()`
     * energy    choice.rs:1132  handle_energy_zone_selection(gs, indices, ..)
     * under_member / live / stage / looked_at / revealed_cards — the same
       `for &i in indices` / `ctx.mfi(&ctx.indices)` shape.
   The C's arms are per-index, and the resume path used to hand them only
   `selected_indices[0]`, so an answer naming N cards applied exactly one of
   them and the rest were dropped. This dispatcher applies the whole answer for
   the zones whose C arm is a per-index mutation, which is the same thing Rust
   does for those zones. The hand arms live in choice_handle_hand_indices
   (above) and are reached through here unchanged.

   `sel` is ALREADY ctx.mfi-mapped (map_choice_index, applied by the caller),
   exactly as the single-index path's `idx` is. Returns 1 when it consumed the
   answer, 0 when this dispatcher does not cover the prompt so the caller falls
   back to the single-index handler unchanged, and -1 for Rust's Err(..). */
int choice_handle_multi_indices(RbAbilityResolver *self, GameState *g,
                                       const RbChoice *ch,
                                       const int *sel, int n_sel)
{
    if (!self || !g || !ch || !sel || n_sel <= 0) return 0;
    int actor = (ch->actor == 0 || ch->actor == 1) ? ch->actor
                                                   : choice_pending_seat(g, 0);
    const char *zone = (ch->zone && ch->zone[0]) ? ch->zone : "hand";
    const char *target = (ch->target && ch->target[0]) ? ch->target : NULL;
    int cur = g->queue.cur;
    int count = ch->count > 0 ? ch->count : 1;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;

    if (rb_core_zone_is(zone, RB_CORE_ZONE_HAND))
        return choice_handle_hand_indices(self, g, ch, sel, n_sel);

    if (rb_core_zone_is(zone, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(zone, RB_CORE_ZONE_WAITROOM)) {
        choice_discard_selection_indices(self, g, sel, n_sel);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_REVEALED_CARDS)) {
        /* select_card.rs:877-959 handle_revealed_cards_selection moves EVERY
           mapped index (`ctx.mfi(&ctx.indices)`); the single-index fallback
           only ever applied one. `sel` is already mfi-mapped by the caller. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbSelectionContext, ctx2_heap);
        if (!ctx2_heap) return 1;
#define ctx2 (*ctx2_heap)
#else
        RbSelectionContext ctx2;
#endif
        memset(&ctx2, 0, sizeof ctx2);
        ctx2.n = n_sel;
        for (int i = 0; i < n_sel && i < RB_MAX_ZONE; i++) ctx2.indices[i] = sel[i];
        ctx2.count = ch->count;
        ctx2.allow_skip = ch->allow_skip;
        rb_resolver_handle_revealed_cards_selection(self, g, &ctx2, NULL);
#ifdef RB_PROFILE_TIGHT
#undef ctx2
#endif
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY)) {
        /* choice.rs:1073-1085 — the ENERGY COST arm. `destination` ==
           "under_member" is excluded upstream (that is a placement, not a
           payment) and so is the energy_state_change form, exactly as the
           single-index arm excludes them. choice.rs:938-952 pays
           `indices.len()` cards in ONE step, so an answer naming N cards pays
           N; the old per-index `pay = 1` charged one and re-prompted. */
        if (!effect_started &&
            !(choice_target_kind(target) == RB_CTK_ENERGY_STATE_CHANGE) &&
            !(choice_target_kind(target) == RB_CTK_UNDER_MEMBER)) {
            int pay = n_sel;
            g->p[actor].energy_active -= pay;
            if (g->p[actor].energy_active < 0) g->p[actor].energy_active = 0;
            g->mods.last_cost_discard_count += pay;
            if (cur >= 0) {
                g->queue.entries[cur].cost_paid = 1;
                g->queue.entries[cur].optional_cost_result = 1;
            }
            int energy_left = g->p[actor].energy_active;
            if (energy_left > 0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                if (!en) return 1;
#else
                char en[80];
#endif
                snprintf(en, 80,
                         "Select energy card to pay (active: %d). Skip when done", energy_left);
                choice_build_reprompt(g, actor, "energy", 0, en, en, 1, NULL, 0);
                return 1;
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 1;
        }
        /* energy_state_change: every named card joins the selection and the
           outstanding count drops by the size of the ANSWER, not by one. */
        if (choice_target_kind(target) == RB_CTK_ENERGY_STATE_CHANGE) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
            if (!cids) return 1;
#else
            int cids[RB_MAX_ZONE];
#endif
            int nc = choice_resolve_zone_ids(g, actor, "energy", sel, n_sel,
                                             cids, RB_MAX_ZONE);
            for (int i = 0; i < nc; i++) {
                int already = 0;
                for (int j = 0; j < g->n_selected_cards; j++)
                    if (g->selected_cards[j] == cids[i]) { already = 1; break; }
                if (!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    g->selected_cards[g->n_selected_cards++] = cids[i];
                already = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cids[i]) { already = 1; break; }
                if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cids[i];
            }
            int left = g->queue.pending.count - nc;
            if (left > 0) {
                g->queue.pending.count = left;
                int w = 0;
                for (int i = 0; i < g->queue.pending.filtered_indices.n; i++) {
                    int drop = 0;
                    for (int j = 0; j < n_sel; j++)
                        if (g->queue.pending.filtered_indices.v[i] == sel[j]) { drop = 1; break; }
                    if (!drop) g->queue.pending.filtered_indices.v[w++] = g->queue.pending.filtered_indices.v[i];
                }
                g->queue.pending.filtered_indices.n = w;
                return 1;
            }
            g->queue.has_pending = 0;
            return 1;
        }
        /* THE PLACEMENT ARM — 「置き場にあるエネルギー1枚をこのメンバーの下に
           置く」. choice.rs:1132 hands the WHOLE `indices` vec to
           handle_energy_zone_selection, which is the C's
           rb_move_handle_energy_zone_selection: it handles N indices, sorts
           them high-to-low so the removals do not shift each other, and
           reverses the batch back into the order the player picked
           (move.c:2119-2146). The C was handing it a one-element array built
           from indices[0] alone (`int eidx[1] = { idx };`), so a two-card pick
           placed one card and removed one from the zone. */
        if (choice_target_kind(target) == RB_CTK_UNDER_MEMBER) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, eids, RB_MAX_ZONE);
            RB_TIGHT_HEAP_ARRAY(int, batch, RB_MAX_ZONE);
            if (!eids || !batch) return 1;
#else
            int eids[RB_MAX_ZONE];
#endif
            int en = rb_zone_cards(g, actor, "energy", eids, RB_MAX_ZONE);
            /* Snapshot the picked IDs BEFORE the call: the function removes the
               cards from the zone, so eids is stale afterwards. Rust's
               `self.selection.moved_cards = cids.into()` is the batch, in
               selection order. */
#ifndef RB_PROFILE_TIGHT
            int batch[RB_MAX_ZONE];
#endif
            int nb = 0;
            for (int i = 0; i < n_sel && nb < RB_MAX_ZONE; i++)
                if (sel[i] >= 0 && sel[i] < en) batch[nb++] = eids[sel[i]];
            if (nb == 0) { rb_resolver_handle_selection_epilogue(self, g); return 1; }
            int uh[RB_STAGE_SIZE];
            int nuh = g->queue.pending.under_hosts.n < RB_STAGE_SIZE
                          ? g->queue.pending.under_hosts.n : RB_STAGE_SIZE;
            for (int hi = 0; hi < nuh; hi++) uh[hi] = g->queue.pending.under_hosts.v[hi];
            rb_move_handle_energy_zone_selection(g, actor, sel, n_sel, count,
                                                "under_member", ch->multiple_targets,
                                                nuh > 0 ? uh : NULL, NULL);
            for (int i = 0; i < nb; i++)
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = batch[i];
            rb_resolver_handle_selection_epilogue(self, g);
            return 1;
        }
        /* default energy destination (the waitroom): one send per named card. */
        {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
            if (!cids) return 1;
#else
            int cids[RB_MAX_ZONE];
#endif
            int nc = choice_resolve_zone_ids(g, actor, "energy", sel, n_sel,
                                             cids, RB_MAX_ZONE);
            for (int i = 0; i < nc; i++) {
                rb_choice_send_to_dst(g, actor, cids[i], "waitroom");
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = cids[i];
            }
            rb_resolver_handle_selection_epilogue(self, g);
            return 1;
        }
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "deck", sel, n_sel, cids, RB_MAX_ZONE);
        const char *dst = target ? target : "hand";
        for (int i = 0; i < nc; i++) {
            rb_choice_send_to_dst(g, actor, cids[i], dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = cids[i];
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_DECK)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "energy_deck", sel, n_sel, cids, RB_MAX_ZONE);
        const char *dst = rb_resolver_move_destination(g)[0]
                            ? rb_resolver_move_destination(g) : "energy_zone";
        for (int i = 0; i < nc; i++) {
            int cid = cids[i];
            rb_waitroom_remove_card(&g->p[actor], cid);
            rb_place_card_in_zone(g, actor, cid, dst, -1);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = cid;
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                g->recently_moved[g->n_recently_moved++] = cid;
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        if (choice_under_member_apply(self, g, actor, sel, n_sel)) return 1;
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
        /* Rust handle_stage_selection (choice.rs:2071-2293) reads EVERY index of
           the answer. This dispatcher had NO stage arm, so a stage prompt
           answered with two indices fell through to the single-index path
           (choice.c:2370-2376) and only indices[0] was applied -- the measured
           "BOTH members" cases: 改札's 「ライブ成功時」 has to wait BOTH opponent
           members (parity_target_player k_kowarey_wait_two, answered {0,1} and
           resolving against one) and a gained-ability target_count pick buffed
           one member of two.

           `sel` is already ctx.mfi-mapped by the caller (choice.c:4894-4896), the
           same map the single-index twin applies at choice.c:3114. Rust reaches
           the member through `player.stage.stage[idx]` for EVERY mapped index
           (choice.rs:2116-2119), i.e. the mapped value is a STAGE SLOT, so a
           producer that shipped no filtered_indices needs the slot table built
           first -- stage_build_filtered_slots is the C's twin of misc.rs:1408-1411
           filling filtered_indices with slot positions. */
        int pl = rb_resolve_target_player(g, (ch->target_player_id && ch->target_player_id[0])
                                                    ? ch->target_player_id : "self");
        if (pl < 0 || pl > 1) pl = actor;
        /* If the producer shipped its own table the caller's ctx.mfi already ran
           it and `sel` holds physical slots; otherwise `sel` still holds answer
           positions that the table built below has to be applied to. */
        int table_preexisting = (g->queue.pending.filtered_indices.n > 0);
        stage_build_filtered_slots(g, pl);
        int cards[RB_STAGE_SIZE];
        int n_cards = 0;
        for (int i = 0; i < n_sel; i++) {
            int slot = table_preexisting ? sel[i] : map_choice_index(&g->queue.pending, sel[i]);
            if (slot < 0 || slot >= RB_STAGE_SIZE) continue;          /* choice.rs:2119 */
            int cid = g->p[pl].stage[slot];
            if (cid == RB_EMPTY_SLOT) continue;                      /* choice.rs:2118 */
            if (!stage_choice_accepts(g, cid)) continue;             /* validate_card */
            int dup = 0;
            for (int k = 0; k < n_cards; k++) if (cards[k] == cid) dup = 1;
            if (dup) continue;
            cards[n_cards++] = cid;
        }

        /* choice.rs:2134-2147 dispatches on the prompt's DECLARED
           StageSelectIntent. The C cannot carry that field -- Rust parks it on
           the PERSISTENT resolver (resolver.rs:197) and every producer that sets
           it lives in another translation unit -- so each intent is recognised by
           the mark its own producer leaves in this port:
             ChangeStateWait     state.c:339 emits the stage prompt with
                                target="change_state"; Rust's producer is
                                change_state.rs:552 / cost/handlers.rs:966.
             CollectTargets      misc.c:527 parks target_selection_eff, the only
                                writer of it; Rust's producer is target.rs:372.
                                The arm IS the recording above, and the caller
                                then re-runs the parked effect with target_count
                                cleared (choice.c:5126-5132), which is Rust's
                                `CollectTargets => return Ok(())` followed by
                                finalize_choice -> resume_pending_actions.
             UnderMemberMove / PlaceEnergyDeckUnder
                                move.c:1269 and move.c:1916 both park
                                choice route=1 (move.c:1279 / :1920) and are
                                answered by the mode==1 arm at choice.c:4864, so
                                they cannot reach this dispatcher; Rust likewise
                                checks resume_under_member_placement BEFORE the
                                zone dispatch (choice.rs:1091-1093). Decline them
                                here so the single-index path keeps owning them
                                byte for byte. */
        if (ch->target && ch->target[0] && strstr(ch->target, "under_member")) return 0;

        /* choice.rs:2129-2133 — the whole `cards` vec joins selection.cards. */
        for (int i = 0; i < n_cards; i++) {
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cards[i];
            stage_publish_selected(g, cards[i]);
        }
        /* choice.rs:2148-2162 ChangeStateWait: the dispatch is on the prompt's
           DECLARED INTENT, not on a target string. Before the effect has
           started the prompt IS the state change, so every chosen member is put
           to wait and last_cost_waited_members carries the set (the C's reader
           of it is state.c:135-141). After the effect has started Rust leaves
           it to the re-driven ChangeState, which in this port is state.c's
           "Honour prior selected_cards relay" (state.c:233-263).

           This block used to be nested in `if (!strcmp(ch->target,
           "change_state"))`, but cost.c's pay_cost_change_state producer
           (handlers.rs:965-966) leaves pending.target EMPTY -- measured
           [STAGE_SELECT_MULTI] ... target=(none) -- so the intent was never
           consumed here and the members the player had picked to wait were
           dropped: PL!S-pb2-042-L paid its wait-2 cost (score leg applied) and
           waited nobody. Rust takes the intent at :2174, BEFORE any zone arm,
           so the take happens here unconditionally. */
        int cost_intent = rb_cost_take_stage_select_intent(g);
        choice_both_activation_answer(g, cost_intent == 1 && n_cards > 0);
        if (cost_intent && n_cards > 0) {
            for (int i = 0; i < n_cards; i++) {
                /* Go through rb_set_orientation (not the bare mods writer):
                   Rust's add_orientation_modifier publishes the state-change
                   event that wait-transition watchers read (Eri PL!-PR-023-PR
                   ab#0's blade), which the C records here. */
                rb_set_orientation(g, cards[i], "wait");
                if (g->n_last_cost_waited_members < RB_STAGE_SIZE)
                    g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                        (int16_t)cards[i];
            }
        }
        RB_DEBUG_LOG( "[STAGE_SELECT_MULTI] n=%d cards=%d target=%s\n", n_sel, n_cards,
                (ch->target && ch->target[0]) ? ch->target : "(none)");
        /* choice.rs:277-286 — this stage pick can be only the FIRST leg of a
           SequentialCost (e.g. Eri PL!-PR-023-PR ab#1's 「メンバー1人を
           ウェイトにし、手札を1枚控え室に置く」). Pay the remaining legs
           BEFORE resuming the effect; a leg that opens its own prompt leaves
           has_pending = 1 and stops the drain below. */
        /* choice.rs:2293 — every arm ends in `Ok(())`, and the answer path then runs
           `handle_selection_epilogue`, whose first move is to clear the prompt. The
           single-index stage twin spells that `rb_resolver_clear_choice_state_and_resume`
           (choice.c:3130) and this arm has to match it: leaving the answered prompt
           in place re-offers the very same selection to the next answer (measured:
           k_kowarey_wait_two answered {0,1} three times, then asserted on a
           selection nothing had consumed). With the prompt gone the caller's
           post-dispatch re-run of the parked effect sees the published
           selection.cards — Rust's `CollectTargets => return Ok(())` +
           `finalize_choice` -> `resume_pending_actions`. */
        rb_resolver_clear_choice_state_and_resume(self);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_LIVE_CARD_ZONE)) {
        /* `select_live_success` is a single-seat verdict question, not a card
           pick; leave it to the single-index handler. */
        if (choice_target_kind(target) == RB_CTK_SELECT_LIVE_SUCCESS) return 0;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "live", sel, n_sel, cids, RB_MAX_ZONE);
        for (int i = 0; i < nc; i++) {
            int cid = cids[i];
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            /* remove from the live zone BY CARD, not by index: the earlier
               removals of this same answer have already shifted the positions. */
            RbPlayer *P = &g->p[actor];
            for (int j = 0; j < P->live.n; j++) {
                if (P->live.cards[j] != cid) continue;
                for (int k = j; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
                if (P->live.n > 0) P->live.n--;
                break;
            }
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (rb_core_zone_is(zone, RB_CORE_ZONE_SELECTED_CARDS)) {
        /* choice.rs:1134-1136 `narrow_selected_pool(indices)` — keep exactly
           the named cards, in the order they were named. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, keep, RB_MAX_ZONE);
        if (!keep) return 1;
#else
        int keep[RB_MAX_ZONE];
#endif
        int nk = 0;
        for (int i = 0; i < n_sel && nk < RB_MAX_ZONE; i++) {
            int idx = sel[i];
            if (idx >= 0 && idx < self->n_selected_cards) keep[nk++] = self->selected_cards[idx];
        }
        for (int i = 0; i < nk; i++) self->selected_cards[i] = keep[i];
        self->n_selected_cards = nk;
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    /* Not one of the arms above: the caller restores the pending choice and
       runs the single-index handler exactly as before. */
    return 0;
}

/* ── same-unit cost: the C's Selection.moved_cards (choice.rs:821) ──────────
 *
 * Rust's resolver is a long-lived field on GameState, so `self.selection`
 * accumulates across every choice of one ability resolution. The C's
 * RbAbilityResolver is a LOCAL at both call sites of
 * rb_resolver_handle_select_card (choice.c:971 and :5332), so
 * `self->n_moved_cards` is back to 0 on EVERY answer and cannot answer
 * "how many of this cost's cards have I already paid?". This file-static is
 * that accumulator: keyed to the queue entry, so a second ability paying its
 * own cost starts from zero. Every terminal exit out of the hand-cost block
 * resets it. */
/* R3d: per-entry same-unit cost accumulator lives in RbResolverState.carried. */
static int same_unit_paid_count(GameState *g, int added)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return added;
    r->carried.same_unit_paid = (int16_t)(r->carried.same_unit_paid + added);
    return r->carried.same_unit_paid;
}

static void same_unit_paid_reset(GameState *g)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.same_unit_paid = 0;
}

int rb_resolver_handle_select_card(RbAbilityResolver *self, GameState *g, const char *selected,
                                    int is_select_action) {
    if (!g || !g->queue.has_pending) return -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbSelectionContext, sel_ctx_heap);
    if (!sel_ctx_heap) return -1;
#define rctx (*sel_ctx_heap)
#define ctx2 (*sel_ctx_heap)
#endif
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    idx = map_choice_index(&g->queue.pending, idx);
    int was_skip = (idx < 0);
    const char *zone = (g->queue.pending.zone && g->queue.pending.zone[0])
                           ? g->queue.pending.zone : "hand";
    const char *target = (g->queue.pending.target && g->queue.pending.target[0])
                             ? g->queue.pending.target : NULL;
    int allow_skip = g->queue.pending.allow_skip;
    int pending_count = g->queue.pending.count > 0 ? g->queue.pending.count : 1;

    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH) ? g->queue.entries[cur].effect_started : 0;
    char cost_act[48]; cost_act[0] = '\0';
    int has_cost = rb_queue_current_cost_action(g, cost_act, sizeof(cost_act));
    int is_reveal = choice_is_reveal_prompt(&g->queue.pending);
    int is_reveal_text = choice_reveal_is_legacy_text(&g->queue.pending);
    int is_cost_reveal = (!effect_started && has_cost && !strcmp(cost_act, "reveal"));

    if (is_reveal) {
        /* choice.rs:981-983 — the flagged hand reveal is handle_reveal_selection
           (choice.rs:1505-1684).  `selected` is passed through RAW: for
           count>0 Rust uses ctx.indices verbatim and ignores the prompt's
           filtered_indices (choice.rs:1520-1531), while the display-index
           mapping `idx` above already applied is the count==0 any_number arm
           the handler performs itself. */
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext rctx; memset(&rctx, 0, sizeof(rctx));
#endif
        rctx.count = g->queue.pending.count;
        rctx.allow_skip = allow_skip;
        rctx.is_reveal = g->queue.pending.is_reveal;
        rctx.blind = g->queue.pending.blind;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0])
            strncpy(rctx.card_type, g->queue.pending.card_type, sizeof(rctx.card_type) - 1);
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0])
            strncpy(rctx.target_player_id, g->queue.pending.target_player_id,
                    sizeof(rctx.target_player_id) - 1);
        rb_resolver_handle_reveal_selection(self, g, &rctx, selected);
        return 1;
    }

    /* A hand prompt carrying cost_values IS a reveal-cost answer even when no
       entry cost is reachable (the inline activation path), which is what
       `is_cost_reveal` requires (handlers.rs:1289-1314). */
    int is_cost_values_prompt = (!was_skip && rb_core_zone_is(zone, RB_CORE_ZONE_HAND) &&
                                 g->queue.pending.cost_values.n > 0);
    if (is_reveal_text || is_cost_reveal || is_cost_values_prompt) {
        /* select_card.rs:668-875 handle_reveal_selection epilogue: reveal the
           picked hand card with Ability provenance, record the cost ledger
           while the cost is still unpaid, then pay any remaining sequential
           sub-costs and resume the answering effect when it reads
           selected_cards. */
        const AbilityEffect *sel_eff = choice_answering_effect(g);
        int uses_selected = choice_effect_uses_selected_cards(sel_eff);
        RB_DEBUG_LOG( "[REVEAL_COST_ANS] eff=%p action=%s uses=%d cur=%d started=%d\n",
                (void *)sel_eff,
                (sel_eff && rb_effect_action_str(sel_eff)) ? rb_effect_action_str(sel_eff) : "-",
                uses_selected, cur, effect_started);
        int revealed_ok = 0;
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 1;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                /* handlers.rs:1289-1314 hands cost_values to the choice, and
                   the answer side rejects any card outside it. The prompt
                   fields survive rb_clear_pending_choice (it only clears the
                   has_pending flag for a non-conditional prompt), so re-offer
                   the SAME choice instead of revealing. */
                if (g->queue.pending.cost_values.n > 0) {
                    Card cc; int face = -1;
                    if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                        face = cc.cost ? (int)cc.cost : rb_card_get_score(&cc);
                        rb_free_card(&cc);
                    }
                    int ok = 0;
                    for (int v = 0; v < g->queue.pending.cost_values.n; v++)
                        if (face == g->queue.pending.cost_values.v[v]) { ok = 1; break; }
                    if (!ok) {
                        RB_DEBUG_LOG( "[COST_VALUES_REJECT] cid=%d face=%d\n", cid, face);
                        g->queue.has_pending = 1;
                        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                        return 1;
                    }
                }
                const char *raw_target = (g->queue.pending.target_player_id &&
                                          g->queue.pending.target_player_id[0])
                                             ? g->queue.pending.target_player_id
                                             : (target ? target : "self");
                int owner = rb_resolve_target_player(g, raw_target);
                if (owner < 0 || owner > 1) owner = -1;
                rb_revealed_push_owner(g, cid, RB_REVEAL_ABILITY, owner);
                if (!effect_started && g->n_revealed_cost_cards < RB_MAX_ZONE)
                    g->revealed_cost_cards[g->n_revealed_cost_cards++] = cid;
                if (uses_selected) {
                    self->n_selected_cards = 0;
                    self->selected_cards[self->n_selected_cards++] = cid;
                }
                if (rb_resolver_resume_eff(g))
                    rb_set_chosen_target(rb_resolver_resume_eff(g), target ? target : "reveal");
                revealed_ok = 1;
            }
        }
        /* select_card.rs:851-858 — shared cost epilogue (sequential cost may
           yield mid-cost here; a resumed sub-cost pausing on its own prompt
           stops and lets the outer resume store that choice). */
        /* The answered prompt is still stamped on g->queue (the answer wrapper
           restores it so this handler can read zone/target); it is NOT a live
           choice. Drop the flag before paying the sequential tail so the test
           below sees only a prompt a resumed sub-cost actually raised. */
        g->queue.has_pending = 0;
        rb_finish_sequential_cost(g);
        if (rb_has_pending_choice(g)) {
            publish_selected_cards(self);
            return 1;
        }
        int requeue_effect = (!effect_started && revealed_ok && uses_selected && sel_eff);
        if (requeue_effect) {
            AbilityEffect *store_eff = (AbilityEffect *)sel_eff;
            rb_queue_store_pending_actions(g, &store_eff, 1);
        }
        /* select_card.rs:859-863 — settle deferred binaries by explicit pay
           verdict, then clear the answered choice state. */
        rb_pay_deferred_costs(g, choice_master_seat(g, g->active), NULL);
        publish_selected_cards(self);
        rb_resolver_clear_choice_state(self);
        if (requeue_effect && cur >= 0 && cur < g->queue.n_entries)
            g->queue.entries[cur].effect_started = 1;
        RB_DEBUG_LOG( "[REVEAL_COST_TAIL] ok=%d requeue=%d n_sel=%d g_sel=%d cur=%d\n",
                revealed_ok, requeue_effect, self->n_selected_cards,
                g->n_selected_cards, cur);
        rb_resolver_resume_pending_actions(self);
        return 1;
    }

    /* Hand-cost payment — faithfully mirrors choice.rs handle_select_card hand-cost block.
       Validates against filtered pool, handles same_unit_name, fixed-count commitment (Rule 9.4.2.3),
       and any_number re-prompt. See choice.rs:476-744. log::debug! kept as comments for parity. */
    if (!effect_started && has_cost && rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) {
        /* B2 / choice.rs:772 and :855 — both arms below read `count`, which is
           ctx.count, the PROMPT count, and it is NOT floored to 1. The C took
           `pending_count`, which the line above floors (`count > 0 ? count : 1`),
           so `cost_count` could never be 0 and `is_any_number` was DEAD: the
           any_number re-prompt arm (choice.rs:855, the C's `if (is_any_number)`)
           was unreachable, and an any_number hand cost fell through to the
           fixed-count arm with a count of 1, which it satisfied after the first
           pick and finalised. cost.c:1442-1443 is what makes the raw 0
           reachable at all: an any_number non-activation cost publishes
           count = 0 and allow_skip = 1.
           NOTE this is deliberately NOT `cost->count`. The fixed-count arm is
           Rust's `if count > 0 && new_card_ids.len() < count` (choice.rs:772),
           i.e. the PROMPT count; cost.count is only the same-unit TOTAL
           (choice.rs:820, taken from rb_entry_cost at choice.c:2191 below). */
        int cost_count = g->queue.pending.count;
        /* The inline debut/activation loop has NO queue entry, so the
           answerer must come from the ability master instead of the last
           prompt seat (measured: actor=1 while the ability host was 3011,
           owned by seat 0, so the OPPONENT paid the optional hand cost and ran
           the gated look). The documented order is the prompt entry's
           player_id, then owner_of_card(activating_card) (abilities.rs:2900-2914,
           rb_resolve_master_id). */
        if (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) {
            int master = rb_resolve_master_id(g);
            if (master >= 0) actor = master;
        }
        /* allow_skip indicates any_number (count==0) in Rust */
        int is_any_number = (cost_count == 0 && allow_skip);
        int moved_before = self->n_moved_cards;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[HCOST] count=%d allow=%d any=%d moved=%d idx=%d skip=%d cur=%d\n",
                    cost_count, allow_skip, is_any_number, self->n_moved_cards, idx,
                    was_skip, g->queue.cur);
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 1;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "hand", ids, RB_MAX_ZONE);
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[HCOST_ZONE] actor=%d n=%d idx=%d cur=%d n_entries=%d\n",
                        actor, n, idx, cur, g->queue.n_entries);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                /* choice.rs:603-611 discard_hand_cost_selection moves the card
                   with util::move_cards(player, ids, Hand, destination, ..), which
                   is what lifts it OUT of the hand. rb_choice_send_to_dst only
                   pushes the destination copy, so without this the paid cost card
                   was simultaneously in hand and in the waitroom.
                   payment.rs:24-33: the destination is the cost node's
                   (PL!S-cl1-006-CL bottoms the deck), defaulting to the 控え室. */
                char cost_dst[32];
                choice_hand_cost_destination(g, &g->queue.pending, cost_dst,
                                             sizeof cost_dst);
                rb_hand_remove_card(&g->p[actor], idx);
                rb_choice_send_to_dst(g, actor, cid, cost_dst);
                /* choice.rs:502,522,720: handle_hand_cost_payment records the pick
                   in `moved_cards` and then set_recently_moved_batch(.., "hand")
                   — never in `ctx.selected_cards`, which Rust only fills for an
                   EFFECT selection (choice.rs:1167). Recording it here published
                   the cost card through publish_selected_cards into
                   g->selected_cards, and a following effect (state.c:314
                   `g->n_selected_cards == 0`) then read the cost card as a prior
                   selection and auto-applied instead of prompting. */
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
                if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++] = cid;
                /* Rust records every cost move (record_card_movement):
                   cards_moved_this_turn and Selection.moved_cards. */
                rb_moved_this_turn_set(g, cid);
                rb_resolver_moved_push(g, cid);
                /* also push movement event for tracking (choice.rs:522 push_movement_event) */
            }
            if (cur >= 0) g->queue.entries[cur].optional_cost_result = 1;
            g->mods.last_cost_discard_count = self->n_moved_cards;
            g->mods.n_last_cost_moved_card_ids = self->n_moved_cards;
            for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++) g->mods.last_cost_moved_card_ids[i] = self->moved_cards[i];
            /* A hand-cost discard is a real movement event: Rust's
               set_recently_moved_batch (payment.rs:193/361) feeds the
               post-loop TAS scan, which is how a hand->discard watcher
               (PL!HS-pb1-003-R ab#1) sees a cost discard at all. cost.c:956-969
               already does exactly this for the cost move_cards path; the
               choice hand-cost path recorded recently_moved but never scanned,
               so the watcher's only scan was the one BEFORE the discard and it
               read an empty batch. */
            if (self->n_moved_cards > moved_before)
                rb_trigger_auto_abilities_for_movement(g, actor);
        } else {
            if (cur >= 0) g->queue.entries[cur].optional_cost_result = 0;
        }
        /* choice.rs:753-773 — `new_card_ids.is_empty()`, i.e. THIS ANSWER MOVED
           NOTHING, ends the hand payment whatever `count` and `allow_skip` are:
           the prompt is dropped and Ok is returned, never a re-offer. The two
           stampings are Rust's own: cards already moved -> cost_paid = true and
           optional_cost_result = Some(true) plus the last_cost_* history, nothing
           moved on a prompt that allowed skipping -> cost_paid = true and
           optional_cost_result = Some(false), and the mandatory-nothing-moved case
           stamps nothing at all.

           The old body only took this exit for `n_moved_cards == 0 && allow_skip`
           and otherwise fell through to the fixed-count re-prompt below, so a
           MANDATORY prompt answered with no cards was offered the same hand for
           ever. That was unreachable while the decline arms intercepted the empty
           answer (choice.c:5043-5065); once they stopped, target_selection looped
           on `[RESUME_ANY] kind=1 zone=hand ... idx=-1` until the run was cut off.
           `moved_before` is the C's spelling of Rust's per-answer `new_card_ids`. */
        if (self->n_moved_cards == moved_before) {
            /* payment.rs:212-236 uses the RESOLUTION-wide moved_cards list:
               a skip on the "select more" re-prompt after earlier picks is a
               COMPLETED cost (optional_cost_result = Some(true)), not a
               decline. self->moved_cards is empty on this fresh answer. */
            int prior_n = 0;
            const int16_t *prior = rb_resolver_moved_cards(g, &prior_n);
            if (prior_n > 0) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = 1;
                }
                g->mods.last_cost_discard_count = prior_n;
                g->mods.n_last_cost_moved_card_ids = prior_n;
                for (int i = 0; i < prior_n && i < RB_MAX_RECENTLY_MOVED; i++)
                    g->mods.last_cost_moved_card_ids[i] = prior ? prior[i] : -1;
            } else if (allow_skip) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = 0;
                }
            }
            rb_choice_free(&self->pending_choice);
            same_unit_paid_reset(g);
            return rb_resolver_clear_choice_state_and_resume(self);
        }
        /* choice.rs:817-865 — same-unit remainder re-prompt. Rust puts this arm
         * BETWEEN the "this answer moved nothing" exit above and the any_number
         * re-prompt below, and it is the ONLY arm whose TOTAL comes from the
         * cost rather than from the prompt: the gate tests the PROMPT count
         * (ctx.count, choice.rs:1031) while `total_needed` reads cost.count
         * (choice.rs:820). The C used one number for both, so 「同じユニット名を
         * 持つカード2枚を控え室に置いてもよい」 — whose prompt asks for ONE card at a
         * time — finalized after the first pick instead of re-prompting for the
         * second: MEASURED prompts=1, one card discarded, no re-prompt, and the
         * player paid 17 for a 2-card cost. */
        {
            const AbilityEffect *cost = rb_entry_cost(g);
            int same_unit = rbe_same_unit_name_bool(cost);
            int prompt_count = g->queue.pending.count;   /* choice.rs:1031 ctx.count */
            int moved_now = self->n_moved_cards - moved_before;
            if (same_unit && prompt_count > 0 && moved_now == prompt_count) {
                int total_needed = rb_effect_count_or(cost, 1);   /* choice.rs:820 */
                /* choice.rs:821 total_moved = self.selection.moved_cards.len().
                 * NOT self->n_moved_cards: that is 0 on every answer. */
                int total_moved = same_unit_paid_count(g, moved_now);
                if (total_moved < total_needed) {                  /* choice.rs:822 */
                    int remaining = total_needed - total_moved;
                    /* choice.rs:828-832 — the unit comes from the FIRST card paid,
                     * not from the one just answered. */
                    const char *unit_name = NULL;
                    if (self->n_moved_cards > 0)
                        unit_name = rb_card_unit_name(self->moved_cards[0]);
                    /* choice.rs:833-839 — the whole hand filtered to that unit.
                     * The C has no `validate` closure at this site, so the unit
                     * test is intersected with the indices the PREVIOUS prompt
                     * offered: that is the validation the player was just shown,
                     * and it is what keeps a different-unit card (lily) out. */
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(int, hand_ids, RB_MAX_ZONE);
                    RB_TIGHT_HEAP_ARRAY(int, same_unit_idxs, RB_MAX_ZONE);
                    if (!hand_ids || !same_unit_idxs) return 1;
#else
                    int hand_ids[RB_MAX_ZONE];
                    int same_unit_idxs[RB_MAX_ZONE];
#endif
                    int n_hand = rb_zone_cards(g, actor, "hand", hand_ids, RB_MAX_ZONE);
                    int n_same = 0;
                    int had_filter = (g->queue.pending.filtered_indices.n > 0);
                    for (int i = 0; i < n_hand && n_same < RB_MAX_ZONE; i++) {
                        const char *u = rb_card_unit_name(hand_ids[i]);
                        if (!unit_name || !u || strcmp(u, unit_name) != 0) continue;
                        if (had_filter) {
                            int keep = 0;
                            for (int k = 0; k < g->queue.pending.filtered_indices.n; k++)
                                if (g->queue.pending.filtered_indices.v[k] == i) { keep = 1; break; }
                            if (!keep) continue;
                        }
                        same_unit_idxs[n_same++] = i;
                    }
                    if (n_same == 0) {
                        /* choice.rs:840-845 returns Err. This hand-cost block has
                         * no error channel, so the payment finalizes rather than
                         * opening a prompt over an empty pool. */
                        g->mods.last_cost_discard_count = self->n_moved_cards;
                        if (cur >= 0) g->queue.entries[cur].cost_paid = 1;
                        same_unit_paid_reset(g);
                        return rb_resolver_clear_choice_state_and_resume(self);
                    }
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, en, 80);
                    if (!en) return 1;
                    snprintf(en, 80,
                             "Select %d more card(s) with the same unit name", remaining);
#else
                    char en[80];
                    snprintf(en, sizeof(en),
                             "Select %d more card(s) with the same unit name", remaining);
#endif
                    /* Rust passes the ja string here too (choice.rs:854);
                     * choice_build_reprompt ignores it ((void)ja, :1349), so the
                     * English text is passed twice, as the energy arm does. */
                    choice_build_reprompt(g, actor, "hand", remaining, en, en, 0,
                                          same_unit_idxs, n_same);
                    g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
                    return 0;
                }
            }
        }
        if (is_any_number) {
            /* any_number: after each pick, re-prompt with skip allowed (choice.rs:680-727) */
            int hand_n = g->p[actor].hand.n;
            if (was_skip) {
                /* player chose to stop — finalize */
                g->mods.last_cost_discard_count = self->n_moved_cards;
                for (int i=0;i<self->n_moved_cards;i++) g->mods.last_cost_moved_card_ids[i]=self->moved_cards[i];
                g->mods.n_last_cost_moved_card_ids=self->n_moved_cards;
                if (cur>=0) g->queue.entries[cur].cost_paid=1;
                rb_choice_free(&g->queue.pending);
                g->queue.has_pending=0;
                same_unit_paid_reset(g);
                return rb_resolver_clear_choice_state_and_resume(self);
            }
            /* payment.rs:309-345: the any_number re-prompt is capped by the
               cost's printed count and fires even when the hand is empty
               (fi=None, "No more matching cards in hand (skip to finish)").
               The old body gated on hand_n > 0, so after paying the only hand
               card (issue2 kanan) the cost closed silently instead of offering
               the skip-to-finish prompt Rust produces. */
            int cost_max_cap = g->queue.pending.max_count > 0
                                   ? g->queue.pending.max_count : 0x7fffffff;
            if (rb_debug_enabled("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[HCOST_CAP] moved=%d cap=%d hand=%d\n",
                        rb_resolver_moved_count(g), cost_max_cap, hand_n);
            if (rb_resolver_moved_count(g) < cost_max_cap) {
                /* payment.rs:420-441 `fi`: the re-prompt offers the
                   still-legal positions in the POST-MOVE hand
                   (`hand_matching_indices(hand_now, validate_card, ..)`).
                   The C passed NULL, so the prompt had no filtered list
                   (dropped as identity) while Rust emitted the matching
                   subset (LL-bp1-001 any_number characters cost: PF 0,1). */
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, av, RB_MAX_ZONE);
                if (!av) return 1;
#else
                int av[RB_MAX_ZONE];
#endif
                int avn = 0;
                {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(int, hand_ids, RB_MAX_ZONE);
                    if (!hand_ids) return 1;
#else
                    int hand_ids[RB_MAX_ZONE];
#endif
                    int hn = rb_zone_cards(g, actor, "hand", hand_ids, RB_MAX_ZONE);
                    for (int i = 0; i < hn && avn < RB_MAX_ZONE; i++) {
                        if (choice_discard_pick_legal(&g->queue.pending, hand_ids[i]))
                            av[avn++] = i;
                    }
                }
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                RB_TIGHT_HEAP_ARRAY(char, ja, 80);
                if (!en || !ja) return 1;
#else
                char en[80]; char ja[80];
#endif
                if (avn > 0) {
                    snprintf(en, sizeof(en), "Select more card(s) from hand for cost (or skip to finish)");
                    snprintf(ja, sizeof(ja), "コストとして手札からさらに選択（スキップで終了）");
                } else {
                    snprintf(en, sizeof(en), "No more matching cards in hand (skip to finish)");
                    snprintf(ja, sizeof(ja), "手札に一致するカードがありません（スキップで終了）");
                }
                choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, av, avn);
                return 0;
            }
            /* cap reached -> finalize */
            g->mods.last_cost_discard_count = self->n_moved_cards;
            if (cur>=0) g->queue.entries[cur].cost_paid=1;
            return rb_resolver_clear_choice_state_and_resume(self);
        }
        /* fixed-count: if we haven't yet picked enough, re-prompt for remaining (choice.rs:570-619) */
        if (cost_count > 0 && self->n_moved_cards < cost_count) {
            int remaining = cost_count - self->n_moved_cards;
            int hand_n = g->p[actor].hand.n;
            if (hand_n == 0) { same_unit_paid_reset(g); return -1; } /* cannot pay */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 64);
            RB_TIGHT_HEAP_ARRAY(char, ja, 64);
            if (!en || !ja) return 1;
            snprintf(en,64,"Select %d more card(s) from hand for cost", remaining);
            snprintf(ja,64,"コストとして手札からさらに%d枚選択", remaining);
#else
            char en[64]; char ja[64];
            snprintf(en,sizeof(en),"Select %d more card(s) from hand for cost", remaining);
            snprintf(ja,sizeof(ja),"コストとして手札からさらに%d枚選択", remaining);
#endif
            /* B2 / choice.rs:775-806 — this arm is NOT unfiltered when the cost
             * carries same_unit_name. Rust derives `same_unit_filter` from the
             * FIRST already-paid card's unit and intersects it with
             * hand_matching_indices(.., require_unit=false), i.e. the re-prompt
             * offers only the remainder of the CHOSEN unit:
             *     let same_unit_filter = if same_unit_name { moved_cards.first()..unit }
             *                              else { None };
             *     let available_idxs = Self::hand_matching_indices(&hand_now, card_db,
             *                                       validate_card, same_unit_filter.as_ref(), false);
             *     let fi = if available_idxs.is_empty() { None } else { Some(available_idxs) };
             *     self.reprompt_hand_cost(.., false, fi, ..);
             * The C passed `(NULL, 0)` here, so every later round re-offered the
             * WHOLE hand: a different-unit card was selectable and, on the empty
             * pool Rust's `fi = None` collapses to, the C still opened a prompt.
             * When the pool is empty Rust's `fi` is None and the re-prompt is
             * UNFILTERED, so that case passes NULL too — see below. */
            const AbilityEffect *fcost = rb_entry_cost(g);
            int fc_same_unit = rbe_same_unit_name_bool(fcost);
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, fc_idxs, RB_MAX_ZONE);
            if (!fc_idxs) return 1;
#else
            int fc_idxs[RB_MAX_ZONE];
#endif
            int fc_n = 0;
            if (fc_same_unit && self->n_moved_cards > 0) {
                const char *fu = rb_card_unit_name(self->moved_cards[0]);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, hand_ids, RB_MAX_ZONE);
                if (!hand_ids) return 1;
#else
                int hand_ids[RB_MAX_ZONE];
#endif
                int nh = rb_zone_cards(g, actor, "hand", hand_ids, RB_MAX_ZONE);
                for (int i = 0; i < nh && fc_n < RB_MAX_ZONE; i++) {
                    const char *u = rb_card_unit_name(hand_ids[i]);
                    if (fu && u && !strcmp(u, fu)) fc_idxs[fc_n++] = i;
                }
            }
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0,
                                  fc_n > 0 ? fc_idxs : NULL, fc_n);
            g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
            return 0;
        }
        /* committed fixed count satisfied -> finalize (choice.rs:730-743) */
        g->mods.last_cost_discard_count = self->n_moved_cards;
        for (int i=0;i<self->n_moved_cards;i++) g->mods.last_cost_moved_card_ids[i]=self->moved_cards[i];
        g->mods.n_last_cost_moved_card_ids=self->n_moved_cards;
        if (cur>=0) g->queue.entries[cur].cost_paid=1;
        /* pay deferred sub-costs if any (choice.rs:737 pay_deferred_costs).
           Rule 9.4.2.2: a cost made of several actions is paid in text order,
           so the deferred binary steps settle after the committed part. */
        rb_pay_deferred_costs(g, actor, NULL);
        same_unit_paid_reset(g);
        return rb_resolver_clear_choice_state_and_resume(self);
    }

    /* Energy zone cost handling (choice.rs:746-800): pay_energy with reprompt.
       GATED on a cost actually being paid: the same zone string is used by
       ordinary move effects (energy_zone -> energy_deck), and without the gate
       they were misrouted as a cost payment -- paying ACTIVE energy and
       re-prompting until the zone drained (parity_bp7 wien: zone 3->3, edeck
       0->0). */
    /* Rust's energy cost arm (choice/select_card.rs:95-107) is gated on
       `!effect_started && zone == Energy && destination != under_member`; it
       does NOT require a "currently inside pay_cost" flag. The C added
       rb_in_cost_payment() because s_cost_depth is already unwound when the
       prompt is ANSWERED (rb_pay_cost returned as soon as it parked), which made
       the any-number 「Eを好きな数だけ支払ってもよい」 re-prompt unreachable on
       the live answer path: one energy was paid and the prompt closed
       (measured: characterization_extra natsumi_sunshine, 1 of 8).
       Keep the guard for ordinary energy moves, but also accept the prompt the
       cost itself parked (route RB_ROUTE_OPTIONAL_COST, cost.c:2133-2160). */
    int energy_cost_prompt = rb_in_cost_payment(g) ||
        g->queue.pending.route == RB_ROUTE_OPTIONAL_COST;
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY) && !effect_started && energy_cost_prompt &&
        !(choice_target_kind(target) == RB_CTK_ENERGY_STATE_CHANGE)) {
        const char *dest = (g->queue.pending.target && g->queue.pending.target[0])
                               ? g->queue.pending.target : NULL;
        if (!dest || !rb_core_zone_is(dest, RB_CORE_ZONE_UNDER_MEMBER)) {
            if (!was_skip) {
                int pay = 1;
                g->p[actor].energy_active -= pay; if (g->p[actor].energy_active<0) g->p[actor].energy_active=0;
                g->mods.last_cost_discard_count += pay; /* reuse for energy tracking parity */
                /* payment.rs:402 gs.mods.add_last_cost_energy(count_paid) --
                   the つ / paid_energy per-unit clauses read THIS counter
                   (score.rs:225-227, resource.rs:1251). */
                g->mods.last_cost_energy_count += pay;
                if (cur>=0) { g->queue.entries[cur].cost_paid=1; g->queue.entries[cur].optional_cost_result=1; }
            }
            int energy_left = g->p[actor].energy_active;
            /* payment.rs:383-394: an 「EをNつまで」 cap bounds the TOTAL across
               re-prompts (printed energy_count - already paid). No cap when the
               cost does not carry `max`. */
            const AbilityEffect *ecap = rb_entry_cost(g);
            int cap_left = 0x7fffffff;
            int maxv = ecap ? rbe_max_int(ecap) : 0;
            if (maxv == 1)
                cap_left = rb_cost_energy_count_any(ecap) - g->mods.last_cost_energy_count;
            if (!was_skip && energy_left>0 && cap_left>0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                RB_TIGHT_HEAP_ARRAY(int, efi, RB_MAX_ZONE);
                if (!en || !efi) return 1;
                snprintf(en,80,"Select energy card to pay (active: %d). Skip when done",energy_left);
#else
                char en[80]; snprintf(en,sizeof(en),"Select energy card to pay (active: %d). Skip when done",energy_left);
                int efi[RB_MAX_ZONE];
#endif
                /* payment.rs:420-441 — the reprompt carries the same active
                   energy prefix (0..energy_left) as the original cost menu. */
                int n_efi = energy_left > RB_MAX_ZONE ? RB_MAX_ZONE : energy_left;
                if (n_efi < 0) n_efi = 0;
                for (int i = 0; i < n_efi; i++) efi[i] = i;
                choice_build_reprompt(g, actor, "energy", 0, en, en, 1, efi, n_efi);
                /* Keep the COST route on the re-prompt: payment.rs re-enters
                   handle_energy_cost_payment for every further payment while
                   entry_cost() is still set, and the C's guard recognises that
                   context by this route (the generic reprompt stamps
                   RB_ROUTE_SELECT_CARDS, which made the second answer fall out
                   of the arm: 2 of 8 paid). */
                g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
                return 0;
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 0;
        }
    }
    /* under_member via stage selection (choice.rs:812-862): MoveCardsPosition context */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE) && g->queue.pending.target && g->queue.pending.target[0] && strstr(g->queue.pending.target,"under_member")) {
        /* resume_host is the card to place and the whole context this arm
           reads; the old resume_eff test was a liveness gate that the host
           prompt does not set (it parks only the card), so every answer was
           discarded. */
        if (rb_resolver_resume_host(g) >=0) {
            int chosen = idx;
            if (chosen>=0 && chosen<3 && g->p[actor].stage[chosen]!=-1) {
                int cid = rb_resolver_resume_host(g);
                g->p[actor].under_cards[chosen].cards[g->p[actor].under_cards[chosen].n++] = cid;
                /* choice/mod.rs:429-451 — clear_all_for_card, record_card_movement,
                 * selection.moved_cards (deduped), state_change=="wait" orientation,
                 * push_movement_event(source_zone -> under_member, effect_only=true),
                 * then recalculate_constants() (the under-card constant grant is
                 * live immediately, e.g. PL!S-bp7-005-R＋ ab#1). */
                rb_mods_clear_card(&g->mods, cid);
                if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid;
                const char *sc = rb_resolver_move_state(g)[0] ? rb_resolver_move_state(g) : NULL;
                if (sc && !strcmp(sc, "wait"))
                    rb_mods_set_orientation(&g->mods, cid, "wait");
                const char *src_zone = rb_cstr(g->queue.pending.draw_source)[0]
                                           ? rb_cstr(g->queue.pending.draw_source) : "stage";
                int cause_seat = -1;
                if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                    const char *pid = g->queue.entries[g->queue.cur].player_id;
                    if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                        cause_seat = pid[1] - '1';
                }
                if (cause_seat < 0) cause_seat = actor;
                rb_record_card_movement(g, cid, rb_zone_id_from_str(src_zone),
                                        RB_ZONEID_UNDER_MEMBER, cause_seat, 1);
                rb_recalc_constants(g);
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 0;
        }
    }
    /* zone dispatch — mirrors choice.rs:863-1049 match Zone::from_str */
    if (rb_core_zone_is(zone, RB_CORE_ZONE_HAND)) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip; ctx2.is_reveal = g->queue.pending.is_reveal;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        ctx2.blind = g->queue.pending.blind;
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        return rb_resolver_handle_hand_selection(self, g, was_skip?NULL:idxbuf);
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DECK)) {
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n=rb_zone_cards(g, actor,"deck",ids,RB_MAX_ZONE);
            if(idx>=0 && idx<n){ int cid=ids[idx]; rb_choice_send_to_dst(g, actor,cid, (g->queue.pending.target && g->queue.pending.target[0])?g->queue.pending.target:"hand"); if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid; }
        }
        rb_resolver_handle_selection_epilogue(self, g); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(zone, RB_CORE_ZONE_WAITROOM)) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_discard_selection(self,g,was_skip?NULL:idxbuf); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_LOOKED_AT)) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip; ctx2.is_reveal = g->queue.pending.is_reveal;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_looked_at_selection(self,g,was_skip?NULL:idxbuf); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_REVEALED_CARDS)) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_revealed_cards_selection(self,g,&ctx2,was_skip?NULL:idxbuf); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY_DECK)) {
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "energy_deck", ids, RB_MAX_ZONE);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                rb_waitroom_remove_card(&g->p[actor], cid);
                const char *dst = rb_resolver_move_destination(g)[0] ?
                    rb_resolver_move_destination(g) : "energy_zone";
                rb_place_card_in_zone(g, actor, cid, dst, -1);
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = cid;
                if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cid;
                if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                    g->recently_moved[g->n_recently_moved++] = cid;
            }
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_ENERGY)) {
        if (choice_target_kind(target) == RB_CTK_ENERGY_STATE_CHANGE) {
            if (was_skip) return 0;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "energy", ids, RB_MAX_ZONE);
            if (idx < 0 || idx >= n) return 0;
            int cid = ids[idx];
            int already = 0;
            for (int i = 0; i < g->n_selected_cards; i++)
                if (g->selected_cards[i] == cid) already = 1;
            if (!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = cid;
            already = 0;
            for (int i = 0; i < self->n_selected_cards; i++)
                if (self->selected_cards[i] == cid) already = 1;
            if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            if (g->queue.pending.count > 1) {
                g->queue.pending.count--;
                int w = 0;
                for (int i = 0; i < g->queue.pending.filtered_indices.n; i++)
                    if (g->queue.pending.filtered_indices.v[i] != idx)
                        g->queue.pending.filtered_indices.v[w++] = g->queue.pending.filtered_indices.v[i];
                g->queue.pending.filtered_indices.n = w;
                return 0;
            }
            g->queue.has_pending = 0;
            return 0;
        }
        /* choice.rs:1116-1123 — a SelectCard over Zone::Energy hands the
           choice's OWN `destination` to move/mod.rs:3302
           handle_energy_zone_selection, whose `dst == Zone::UnderMember` arm
           (:3336-3347) is the 「エネルギー置き場にあるエネルギー1枚をこの
           メンバーの下に置く」 placement. This arm had NO such case, so the
           selected energy was unconditionally routed to the WAITROOM: no
           under_cards entry was ever created and the chained effect after the
           cost never ran. `target` is where the C stores that destination
           (rb_resolver_store_pending_choice, the `target` field of the flat
           RbChoice, the same field the `energy_state_change` branch above
           already tests). */
        if (choice_target_kind(target) == RB_CTK_UNDER_MEMBER) {
            if (was_skip || idx < 0) {
                /* move/mod.rs:3337-3344 — an empty selection drops the pending
                   「そうした場合」 actions and records the decline, so the
                   chained effect does not still fire. */
                rb_queue_take_pending_actions(g);
                if (cur >= 0 && cur < RB_QUEUE_DEPTH)
                    g->queue.entries[cur].optional_cost_result = 0;
                rb_resolver_clear_choice_state_and_resume(self);
                return 0;
            }
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, eids, RB_MAX_ZONE);
            if (!eids) return 0;
#else
            int eids[RB_MAX_ZONE];
#endif
            int en = rb_zone_cards(g, actor, "energy", eids, RB_MAX_ZONE);
            if (idx >= en) { rb_resolver_handle_selection_epilogue(self, g); return 0; }
            int eidx[1] = { idx };
            /* resolver.rs:1317 publishes `gs.activating_card = activating_card`
               for the WHOLE resolution, so by answer time Rust still holds the
               ability's card. The C restores activating_card when the
               activation frame unwinds, and a nested auto scan may leave a
               DIFFERENT card there; the parked prompt's host is the surviving
               identity (same rule as pos_swap_with_cause below). Measured:
               place_energy_under_member read act=3006 (the watcher) instead of
               the tutor 3007, so it resolved the host slot from the watcher's
               stage position instead of the moved member's. */
            int saved_act_under = g->activating_card;
            if (rb_resolver_resume_host(g) >= 0) g->activating_card = rb_resolver_resume_host(g);
            int uh[RB_STAGE_SIZE];
            int nuh = g->queue.pending.under_hosts.n < RB_STAGE_SIZE
                          ? g->queue.pending.under_hosts.n : RB_STAGE_SIZE;
            for (int hi = 0; hi < nuh; hi++) uh[hi] = g->queue.pending.under_hosts.v[hi];
            rb_move_handle_energy_zone_selection(g, actor, eidx, 1, pending_count,
                                                "under_member",
                                                g->queue.pending.multiple_targets,
                                                nuh > 0 ? uh : NULL, NULL);
            g->activating_card = saved_act_under;
            /* move/mod.rs:3358 — self.selection.moved_cards = cids. */
            if (idx < en && self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = eids[idx];
            /* The standard epilogue every other arm ends on, so the chained
               「そうした場合」 effect still runs and a pending reprompt is
               honoured (choice.rs:1116-1123 returns straight into the outer
               answer loop, not a bespoke teardown). */
            rb_resolver_handle_selection_epilogue(self, g);
            return 0;
        }
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n=rb_zone_cards(g, actor,"energy",ids,RB_MAX_ZONE);
            if(idx>=0 && idx<n){
                int cid=ids[idx];
                /* choice.rs:1116-1123 hands the Choice's own destination to
                   handle_energy_zone_selection. The C had the waitroom
                   hardcoded here, so a move effect whose destination is the
                   ENERGY DECK (parity_bp7 wien) parked its card in the
                   waitroom instead. resume_move_destination is the C slot the
                   move prompt parks that destination in. */
                const char *dst = rb_resolver_move_destination(g)[0]
                                      ? rb_resolver_move_destination(g) : "waitroom";
                rb_move_handle_energy_zone_selection(g, actor, &idx, 1, pending_count,
                                                     dst, 0, NULL, NULL);
                if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid;
            }
        }
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_SELECTED_CARDS)) {
        if (!was_skip && idx>=0 && idx<self->n_selected_cards) {
            int keep = self->selected_cards[idx];
            self->n_selected_cards=1; self->selected_cards[0]=keep;
        } else if (was_skip) self->n_selected_cards=0;
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_LIVE_CARD_ZONE)) {
        if (!was_skip) {
            if (choice_target_kind(target) == RB_CTK_SELECT_LIVE_SUCCESS) {
                rb_handle_live_success_choice(g, actor, idx);
            } else {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
                if (!ids) return 0;
#else
                int ids[RB_MAX_ZONE];
#endif
                int n=rb_zone_cards(g, actor,"live",ids,RB_MAX_ZONE);
                if(idx>=0 && idx<n){
                    int cid=ids[idx];
                    if(self->n_selected_cards<RB_MAX_RECENTLY_MOVED)
                        self->selected_cards[self->n_selected_cards++]=cid;
                    /* Rust select_card.rs:249-255: a plain `select` action PEEKS
                       (take_live_card_zone_selection, card left in place); only
                       the non-select move_live_card_zone_cards path removes it.
                       Removing unconditionally lost the selected live card from
                       every zone during plain-select re-prompts (soak cards
                       3055/3130/3127). */
                    if (!is_select_action) {
                        for(int i=idx;i<g->p[actor].live.n-1;i++)
                            g->p[actor].live.cards[i]=g->p[actor].live.cards[i+1];
                        if(g->p[actor].live.n>0) g->p[actor].live.n--;
                    }
                }
            }
        }
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_STAGE)) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_stage_selection(self,g,&ctx2,was_skip?NULL:idxbuf); return 0;
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        int picked[1];
        int np = 0;
        if (!was_skip && idx >= 0) picked[np++] = idx;
        if (choice_under_member_apply(self, g, actor, picked, np)) return 0;
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (!strcmp(zone,"success_live_zone") || !strcmp(zone,"success")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type && g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        rb_resolver_handle_success_live_zone_selection(self,g,&ctx2,was_skip?NULL:selected); return 0;
    }
    /* fallback */
    if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
        if (!ids) return 1;
#else
        int ids[RB_MAX_ZONE];
#endif
        int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
        if (idx >= 0 && idx < n) {
            int cid = ids[idx];
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            if (rb_resolver_resume_eff(g)) rb_set_chosen_target(rb_resolver_resume_eff(g), zone);
        }
    }
    return rb_resolver_clear_choice_state_and_resume(self);
#ifdef RB_PROFILE_TIGHT
#undef rctx
#undef ctx2
#endif
}

/* ── handle_hand_selection (choice.rs:1083) — faithful ──
   C6 keep-N-shuffle-rest: selected hand cards are KEPT, rest shuffled under deck.
   Phase 1 = self, Phase 2 = opponent. Also handles fixed-count reprompt (Rule 9.4.2.3)
   and any_number accumulation via execute_selected_cards_from_zone. */
int rb_resolver_handle_hand_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g || !g->queue.has_pending) return -1;
    int actor_pending = choice_pending_seat(g, g->active);
    const char *cur_zone = rb_cstr(g->queue.pending.zone);
    int is_c6 = (g->keep_shuffle_under_phase > 0);
    /* Rust: mapped_indices = ctx.mfi(ctx.indices) — filtered_indices mapping */
    int sel_idx = selected ? atoi(selected) : -1;
    int is_skip = (sel_idx < 0);
    int pending_count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    /* C6 keep_shuffle phase handling (choice.rs:1100-1206) */
    if (is_c6) {
        int phase = g->keep_shuffle_under_phase;
        int count_needed = g->keep_shuffle_under_count >0 ? g->keep_shuffle_under_count : pending_count;
        if (!is_skip) {
            if (g->keep_shuffle_under_selected_n < RB_MAX_HAND) g->keep_shuffle_under_selected[g->keep_shuffle_under_selected_n++] = sel_idx;
        }
        if (phase == 1) {
            /* validate: if hand_idx empty && allow_skip false && count>0 => error */
            if (is_skip && !allow_skip && count_needed>0) return -1;
            /* Record chosen positions; if still need more, re-prompt (choice.rs:1122-1145) */
            int need = count_needed > g->keep_shuffle_under_selected_n ? count_needed - g->keep_shuffle_under_selected_n : 0;
            int snapshot_n = g->keep_shuffle_under_snapshot_n[0];
            int available = snapshot_n - g->keep_shuffle_under_selected_n;
            if (!is_skip && need>0 && available>0) {
                char en[64]; snprintf(en,sizeof(en),"Select up to %d more card(s) from hand to keep", need);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_CHOICE_VAR(ch_heap);
                if (!ch_heap) return 0;
#define ch (*ch_heap)
#else
                RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
#endif
                ch.kind=RB_CHOICE_SELECT_CARD; rb_choice_set_str(&ch.zone,"hand");
                ch.count=need; ch.allow_skip=1; rb_choice_set_description(&ch,en);
                ch.actor=actor_pending;
                rb_choice_move(&g->queue.pending, &ch); g->queue.has_pending=1;
                return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
            }
            /* move self non-selected to deck bottom using snapshot (choice.rs:1151) */
            RbPlayer *P = &g->p[actor_pending];
            int keep_set[RB_MAX_HAND]={0};
            for(int i=0;i<g->keep_shuffle_under_selected_n;i++) if(g->keep_shuffle_under_selected[i]>=0 && g->keep_shuffle_under_selected[i]<RB_MAX_HAND) keep_set[g->keep_shuffle_under_selected[i]]=1;
            /* Need to move based on snapshot order: snapshot is hand at prompt time */
            for(int i=snapshot_n-1;i>=0;i--) if(!keep_set[i]) {
                int cid = g->keep_shuffle_under_snapshot[0][i];
                /* remove from current hand if present */
                for(int j=0;j<P->hand.n;j++) if(P->hand.cards[j]==cid){ for(int k=j;k<P->hand.n-1;k++) P->hand.cards[k]=P->hand.cards[k+1]; P->hand.n--; break; }
                /* BOUND: every other deck writer in the tree guards this with
                   `n < RB_MAX_ZONE` (draw.c:821, draw.c:828 and others). These two
                   C6 keep-N-shuffle-under writes did not, so a full deck walks off
                   the end of RbBag.cards[RB_MAX_ZONE]. The cards are moved
                   SNAPSHOT order (Rust choice.rs:1151/1176 iterates the snapshot),
                   so bounding loses nothing. */
                if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++]=cid;
            }
            g->keep_shuffle_under_selected_n=0;
            /* Snapshot opponent hand before prompting (choice.rs:1154) */
            RbPlayer *Opp = &g->p[actor_pending ^ 1];
            g->keep_shuffle_under_snapshot_n[1]=Opp->hand.n;
            for(int i=0;i<Opp->hand.n && i<RB_MAX_HAND;i++) g->keep_shuffle_under_snapshot[1][i]=Opp->hand.cards[i];
            int opp_len = g->keep_shuffle_under_snapshot_n[1];
            int pick = count_needed; if(pick>opp_len) pick=opp_len;
            g->keep_shuffle_under_phase=2;
            self->spawn_target = 1; self->spawn_target_set=1;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_CHOICE_VAR(ch_heap);
            if (!ch_heap) return 0;
#define ch (*ch_heap)
#else
            RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
#endif
            ch.kind=RB_CHOICE_SELECT_CARD; rb_choice_set_str(&ch.zone,"hand");
            { char descbuf[128]; snprintf(descbuf,sizeof descbuf,"Select up to %d card(s) to keep", count_needed);
              rb_choice_set_description(&ch,descbuf); }
            ch.count=pick; ch.allow_skip=1;
            ch.actor=actor_pending ^ 1;
            rb_choice_move(&g->queue.pending, &ch); g->queue.has_pending=1;
            return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        if (phase == 2) {
            /* phase 2: move opponent non-selected using snapshot[1] (choice.rs:1176-1204) */
            int opp = actor_pending ^ 1;
            RbPlayer *P = &g->p[opp];
            int snap_n = g->keep_shuffle_under_snapshot_n[1];
            int keep_set[RB_MAX_HAND]={0};
            for(int i=0;i<g->keep_shuffle_under_selected_n;i++) if(g->keep_shuffle_under_selected[i]>=0) keep_set[g->keep_shuffle_under_selected[i]]=1;
            for(int i=snap_n-1;i>=0;i--) if(!keep_set[i]) {
                int cid = g->keep_shuffle_under_snapshot[1][i];
                for(int j=0;j<P->hand.n;j++) if(P->hand.cards[j]==cid){ for(int k=j;k<P->hand.n-1;k++) P->hand.cards[k]=P->hand.cards[k+1]; P->hand.n--; break; }
                /* BOUND: every other deck writer in the tree guards this with
                   `n < RB_MAX_ZONE` (draw.c:821, draw.c:828 and others). These two
                   C6 keep-N-shuffle-under writes did not, so a full deck walks off
                   the end of RbBag.cards[RB_MAX_ZONE]. The cards are moved
                   SNAPSHOT order (Rust choice.rs:1151/1176 iterates the snapshot),
                   so bounding loses nothing. */
                if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++]=cid;
            }
            g->keep_shuffle_under_phase=0;
            g->keep_shuffle_under_snapshot_n[0]=0; g->keep_shuffle_under_snapshot_n[1]=0;
            g->keep_shuffle_under_selected_n=0;
            self->spawn_target_set=0;
            /* perform draw 3 for both directly and clear pending draw (choice.rs:1187-1204) */
            for(int pl=0;pl<2;pl++) for(int i=0;i<3;i++) rb_draw(g, pl);
            rb_queue_take_pending_actions(g);
            rb_resolver_handle_selection_epilogue(self, g);
            return 0;
        }
    }
    /* ── Non-C6 hand SELECTION — choice.rs:1305-1543 ──────────────────────────
       G1. This arm used to RECORD the pick into `self->selected_cards` and then
       fall straight through to the epilogue, expecting the zone move to arrive
       from `g->queue.deferred`. That field is NULL for a QUEUED ability (the
       ability carries itself in `queue.entries[cur]` and the drain re-enters it),
       so `def=0x0` in the resume trace and the chosen card was never moved: the
       prompt was answered, the selection recorded, and the card stayed in hand.

       Rust does the move IN THIS HANDLER. `handle_hand_selection` calls
       `self.execute_selected_cards_from_zone(gs, Zone::Hand.to_str(), &all_idxs,
       ..)` (choice.rs:1461-1474) and only THEN decides what to do with the
       accumulator, so this port now does the same. The C twin already exists and
       is what the multi-index arm of this same file uses:
       rb_resolver_execute_selected_cards_from_zone -> rb_move_execute_selected_cards_from_zone
       (move.c:2460, the port of effects/move/mod.rs:2656 `execute_selected_cards_from_zone`). It applies the prompt's
       own card_type / cost_limit / cost_total / group / characters filters,
       resolves the destination through rb_entry_destination, records the
       movement, and can raise a sub-choice (stage placement, success
       replacement, deck_top_or_bottom) — none of which the removed hand-rolled
       `rb_hand_remove_card` + `rb_choice_send_to_dst` pair did. That pair also
       sent the card to `pending.target`, which holds the SEAT ("self"/
       "opponent"), never a zone.

       `all_idxs` (choice.rs:1469-1480) is the current pick PLUS the hand
       position of every card already in `self.selection.cards`. Rust's
       `self.selection` is a field of the PERSISTENT resolver; the C's
       RbAbilityResolver is memset to 0 at every answer
       (rb_resume_with_choice_indices_internal), so the C's carrier for that
       cross-round accumulator is the published `g->selected_cards`, which
       publish_selected_cards fills from the resolver before each re-prompt. A
       stale id is harmless: Rust's merge loop only looks up ids still in hand. */
    /* select_card.rs:527 `!hand_idx.is_empty() && ctx.count == 0 && ctx.allow_skip`
       -- the RAW prompt count, not the floored pending_count above (that
       `> 0 ? count : 1` shape is exactly what the COST arm stopped using at
       :2484). With the floored value this arm was DEAD, so an any_number effect
       selection finalized after ONE pick: parity_draw_flat
       mirakura_discard_then_draws_count_plus_one expects Rust's re-ask after the
       discard (card_ability_test.rs:399-419). */
    int is_any_number = (g->queue.pending.count == 0 && allow_skip);
    if (is_skip && !allow_skip && pending_count>0) return -1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids_heap, RB_MAX_ZONE);
    if (!ids_heap) return -1;
#define ids ids_heap
#else
    int ids[RB_MAX_ZONE];
#endif
    /* The hand belongs to the prompt's TARGET seat, not to whoever answers:
       select_card.rs:534/:560/:597/:611 resolve every hand read through
       ctx.target_player_id (selection.rs:39-43 fills it from the effect's
       action_by), and the C producer stamps that same string on the pending
       choice (move.c:1115-1117). Reading `actor_pending` made an
       opponent-performed discard scan the ACTIVATOR's empty hand
       (PL!S-pb1-002-R accept: [HAND_ARM] n=0, nothing discarded, the
       conditional then took the negation branch). */
    int hand_seat = actor_pending;
    if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) {
        int t = rb_resolve_target_player(g, g->queue.pending.target_player_id);
        if (t >= 0) hand_seat = t;
    }
    int n = rb_zone_cards(g, hand_seat, "hand", ids, RB_MAX_ZONE);
    int mapped = sel_idx;   /* ctx.mfi already applied by the caller */
    int picked_here = (mapped >= 0 && mapped < n) ? 1 : 0;

    if (!is_skip && picked_here && pending_count > 0 && 1 < pending_count) {
        /* PARTIAL pick — choice.rs:1309-1368. The cards chosen so far go into the
           accumulator and the prompt is re-offered for the remainder; the move
           happens once, on the complete answer. */
        int cid = ids[mapped];
        /* The C resolver is rebuilt per answer, so carry the earlier rounds'
           picks from the published g->selected_cards (only entries present in
           this prompt's zone -- ids -- belong to this selection). */
        self->n_selected_cards = 0;
        for (int k = 0; k < g->n_selected_cards; k++) {
            int prev = g->selected_cards[k];
            int in_zone = 0;
            for (int i = 0; i < n; i++) if (ids[i] == prev) { in_zone = 1; break; }
            if (!in_zone) continue;
            int dup0 = 0;
            for (int j = 0; j < self->n_selected_cards; j++)
                if (self->selected_cards[j] == prev) { dup0 = 1; break; }
            if (!dup0 && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = prev;
        }
        /* choice.rs:1333 `let remaining = ctx.count - hand_idx.len()` — the count
           is this answer's pick, not the accumulator. */
        int remaining = pending_count - 1;
        char en[80]; char ja[80];
        snprintf(en, sizeof(en), "Select %d more card(s) from hand", remaining);
        snprintf(ja, sizeof(ja), "手札からさらに%d枚選択", remaining);
        /* choice.rs:1334-1347 `fi`: the candidates are the hand positions NOT
           already in `all_hand_idxs`. Rust builds all_hand_idxs from the
           prior selection.cards PLUS this answer's picked positions, and only
           then records this pick into selection.cards. Excluding by card id
           after recording it dropped every duplicate copy of the picked card
           at other positions (chisato draw2/discard2: PF 2,3 not 1,2,3). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, avail_heap, RB_MAX_ZONE);
        if (!avail_heap) return 0;
#define avail avail_heap
#else
        int avail[RB_MAX_ZONE];
#endif
        int avail_n = 0;
        for (int i = 0; i < n; i++) {
            if (i == mapped) continue;
            int dup = 0;
            for (int j = 0; j < self->n_selected_cards; j++)
                if (self->selected_cards[j] == ids[i]) { dup = 1; break; }
            if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
        }
        int exists = 0;
        for (int i = 0; i < self->n_selected_cards; i++)
            if (self->selected_cards[i] == cid) { exists = 1; break; }
        if (!exists && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            self->selected_cards[self->n_selected_cards++] = cid;
        publish_selected_cards(self);
        RB_DEBUG_LOG("[HAND_PARTIAL] mapped=%d picked_cid=%d n=%d fi_in=%d acc=%d avail0=%d\n",
                     mapped, cid, n, g->queue.pending.filtered_indices.n,
                     self->n_selected_cards, avail_n > 0 ? avail[0] : -1);
        choice_build_reprompt(g, actor_pending, "hand", remaining, en, ja, 0, avail, avail_n);
#ifdef RB_PROFILE_TIGHT
#undef avail
#endif
        return 0;
    }

    if (!is_skip && picked_here && is_any_number) {
        /* any_number batch — choice.rs:1369-1430. Move THIS pick through the
           shared executor, record the moved id (choice.rs:1382-1384), then
           re-offer with skip. */
        int hand_idx[1]; hand_idx[0] = mapped;
        const char *chars[16];
        int n_chars = choice_characters_arg(&g->queue.pending, chars, 16);
        rb_resolver_execute_selected_cards_from_zone(self, g, "hand", hand_idx, 1,
            (g->queue.pending.card_type && g->queue.pending.card_type[0]) ? g->queue.pending.card_type : NULL,
            choice_prompt_cost_limit(&g->queue.pending),
            (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) ? g->queue.pending.cost_limit_op : NULL,
            choice_prompt_cost_total(&g->queue.pending),
            (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) ? g->queue.pending.cost_total_op : NULL,
            (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) ? g->queue.pending.filter_group : NULL,
            n_chars ? chars : NULL, n_chars,
            (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) ? g->queue.pending.target_player_id : NULL);
        if (rb_has_pending_choice(g)) return 0;   /* a sub-choice took over */
        int moved_here = ids[mapped];
        int already = 0;
        for (int i = 0; i < self->n_selected_cards; i++)
            if (self->selected_cards[i] == moved_here) { already = 1; break; }
        if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            self->selected_cards[self->n_selected_cards++] = moved_here;
        publish_selected_cards(self);
        /* select_card.rs:527 re-prompts after ANY non-empty pick -- the guard
           is `!hand_idx.is_empty() && ctx.count == 0 && ctx.allow_skip`, NOT
           "the hand still has cards": with an empty hand the re-prompt is
           offered with fi=None and the next answer is the skip that finishes.
           The C's hand-empty shortcut dropped that final prompt
           (parity_draw_flat mirakura_discard_then_draws_count_plus_one asserts
           the re-ask, card_ability_test.rs:399-419). */
        {
            /* select_card.rs:554-569 `fi`: the reprompt's candidate positions
               are read from the POST-MOVE hand, not from the pre-move `ids[]`
               snapshot. Discarding hand[0] shifts the survivor to index 0, so
               reusing the old positions emitted PF 1 where Rust emitted PF 0
               (q241 hand_discard_batch_*, 9x PH Main N cluster). */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, out_heap, RB_MAX_ZONE);
            if (!out_heap) return 0;
#define out out_heap
#else
            int out[RB_MAX_ZONE];
#endif
            int out_n = 0;
            int now_n = rb_zone_cards(g, hand_seat, "hand", ids, RB_MAX_ZONE);
            for (int i = 0; i < now_n; i++) {
                int cid = ids[i];
                if (!choice_discard_pick_legal(&g->queue.pending, cid)) continue;
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { dup = 1; break; }
                if (!dup && out_n < RB_MAX_ZONE) out[out_n++] = i;
            }
            char en[96]; char ja[96];
            snprintf(en, sizeof(en), "Select more card(s) from hand (or skip to finish)");
            snprintf(ja, sizeof(ja), "手札からさらに選択（スキップで終了）");
            choice_build_reprompt(g, actor_pending, "hand", 0, en, ja, 1, out, out_n);
#ifdef RB_PROFILE_TIGHT
#undef out
#endif
            return 0;
        }
        self->n_selected_cards = 0;
        rb_resolver_handle_selection_epilogue(self, g);
        return 0;
    }

    /* COMPLETE (or empty) pick — choice.rs:1431-1526. This is the move G1 was
       missing: the executor is what lifts the cards out of the hand and places
       them in the destination zone. */
    {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, all_idxs_heap, RB_MAX_ZONE);
        if (!all_idxs_heap) return 0;
#define all_idxs all_idxs_heap
#else
        int all_idxs[RB_MAX_ZONE];
#endif
        int n_all = 0;
        if (picked_here) all_idxs[n_all++] = mapped;
        /* select_card.rs:589-605 -- Rust merges the accumulator into this
           answer's picks by POSITION:
               for (hidx, cid) in hand_cards.iter().enumerate() {
                   if self.selection.cards.contains(cid) && !all_hand_idxs.contains(&hidx) {
                       all_hand_idxs.push(hidx);
                   }
               }
           Rust's card ids are PER-INSTANCE, so one accumulator entry can only
           ever match its own hand position. C ids are TEMPLATE ids: four filler
           copies in hand share one id, so a by-id match pulled EVERY copy in
           (measured parity_draw_flat Chisato: a 1-card pick answered a
           discard-2 prompt with n_all=4 and the hand went 4 -> 0). Consume each
           accumulator entry at most once -- the C analogue of per-instance
           identity. A position already in all_idxs (the pick itself) consumes
           nothing, so the entry moves to the next copy instead. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, acc_used_heap, RB_MAX_RECENTLY_MOVED);
        if (!acc_used_heap) return 0;
#define acc_used acc_used_heap
#else
        int acc_used[RB_MAX_RECENTLY_MOVED];
#endif
        int n_acc_used = 0;
        for (int h = 0; h < n && n_all < RB_MAX_ZONE; h++) {
            int acc_pos = -1;
            for (int i = 0; i < g->n_selected_cards; i++) {
                if (g->selected_cards[i] != ids[h]) continue;
                int used = 0;
                for (int k = 0; k < n_acc_used; k++)
                    if (acc_used[k] == i) { used = 1; break; }
                if (!used) { acc_pos = i; break; }
            }
            if (acc_pos < 0) continue;
            int dup = 0;
            for (int i = 0; i < n_all; i++) if (all_idxs[i] == h) { dup = 1; break; }
            if (dup) continue;
            all_idxs[n_all++] = h;
            acc_used[n_acc_used++] = acc_pos;
        }
#ifdef RB_PROFILE_TIGHT
#undef acc_used
#endif
        RB_DEBUG_LOG( "[HAND_ARM] mapped=%d picked_here=%d skip=%d pending_count=%d raw_count=%d n=%d n_all=%d acc=%d zone='%s'\n",
                mapped, picked_here, is_skip, pending_count, g->queue.pending.count, n, n_all,
                g->n_selected_cards, rb_cstr(g->queue.pending.zone));
        if (n_all > 0) {
            /* choice.rs:1475-1482 `selected_hand_ids` is snapshotted BEFORE the
               move, so the keep_selected assignment below names the cards this
               answer chose rather than whatever survived the filters. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, selected_hand_ids_heap, RB_MAX_ZONE);
            if (!selected_hand_ids_heap) return 0;
#define selected_hand_ids selected_hand_ids_heap
#else
            int selected_hand_ids[RB_MAX_ZONE];
#endif
            for (int i = 0; i < n_all; i++) selected_hand_ids[i] = ids[all_idxs[i]];
            const char *chars[16];
            int n_chars = choice_characters_arg(&g->queue.pending, chars, 16);
            /* payment.rs:193/:361 `set_recently_moved_batch(
               self.selection.moved_cards.clone(), Some("hand"))`: a HAND COST's
               moved cards REPLACE the batch, so a following per-unit count sees
               exactly what the cost moved -- not the played card's hand->stage
               move plus the cost picks. The C appended, so 大沢瑠璃乃's
               「その枚数に1を足した枚数」 drew one extra (parity_sequential
               p_discard_two_draw_three). Only cost prompts replace; an EFFECT
               selection keeps the append. */
            {
                char ca[48];
                if (rb_queue_cost_action_for_choice(g, &g->queue.pending, ca, sizeof(ca), NULL))
                    g->n_recently_moved = 0;
            }
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", all_idxs, n_all,
                (g->queue.pending.card_type && g->queue.pending.card_type[0]) ? g->queue.pending.card_type : NULL,
                choice_prompt_cost_limit(&g->queue.pending),
                (g->queue.pending.cost_limit_op && g->queue.pending.cost_limit_op[0]) ? g->queue.pending.cost_limit_op : NULL,
                choice_prompt_cost_total(&g->queue.pending),
                (g->queue.pending.cost_total_op && g->queue.pending.cost_total_op[0]) ? g->queue.pending.cost_total_op : NULL,
                (g->queue.pending.filter_group && g->queue.pending.filter_group[0]) ? g->queue.pending.filter_group : NULL,
                n_chars ? chars : NULL, n_chars,
                (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) ? g->queue.pending.target_player_id : NULL);
            if (rb_has_pending_choice(g)) return 0;   /* a sub-choice took over */
            /* choice.rs:1486-1525 keep_selected: the accumulator survives only
               when the effect that asked CONSUMES `selected_cards`. */
            int keep_selected = 0;
            if (self->current_effect &&
                choice_effect_uses_selected_cards(self->current_effect)) keep_selected = 1;
            if (!keep_selected) {
                const AbilityEffect *entry_eff = rb_entry_effect(g);
                if (entry_eff && choice_effect_uses_selected_cards(entry_eff)) keep_selected = 1;
            }
            g->n_selected_cards = 0;
            self->n_selected_cards = 0;
            if (keep_selected)
                for (int i = 0; i < n_all && i < RB_MAX_RECENTLY_MOVED; i++) {
                    g->selected_cards[g->n_selected_cards++] = selected_hand_ids[i];
                    self->selected_cards[self->n_selected_cards++] = selected_hand_ids[i];
                }
        }
    }

    if (allow_skip) {
        int cur = g->queue.cur;
        /* choice.rs:1486-1525 keep_selected ... plus the optional latch:
           Rust writes `entry.optional_cost_result` on the entry that owns the
           prompt. The inline path has no entry, so the same latch goes on the
           queue-level fallback (RbAbilityQueue.last_optional_cost_result,
           consumed by compound.c:847-850) exactly like the pay/skip arms in
           choice.c/cost.c. Without it a following conditional_on_optional read
           "unset" and took the negation branch even when the card was moved. */
        int has_move = (self->n_moved_cards>0 || !is_skip);
        if (cur>=0 && cur < g->queue.n_entries) {
            g->queue.entries[cur].optional_cost_result = has_move ? 1 : 0;
            if (is_skip && pending_count>0 && self->n_moved_cards==0 && strcmp(cur_zone,"")!=0) {
                /* opponent action exception: don't clear if target opponent */
                int is_opp = (g->queue.pending.target && g->queue.pending.target[0] && strstr(g->queue.pending.target,"opponent"));
                if (!is_opp) rb_queue_take_pending_actions(g);
            }
        } else {
            g->queue.last_optional_cost_result = has_move ? 1 : 2;
        }
    }
    return rb_resolver_handle_selection_epilogue(self, g), 0;
#ifdef RB_PROFILE_TIGHT
#undef selected_hand_ids
#undef all_idxs
#undef ids
#endif
}


/* Faithful port of choice.rs:2038 filter_discard_by_budget.
   Computes remaining_budget = cost_total - sum(selected cost), then filters
   waitroom indices by cost <= remaining_budget when operator is "<=".
   Mirrors Rust signature (remaining_budget, Vec<usize>) as out_remaining + return count;
   pending indices are written to out_indices. */
int rb_resolver_filter_discard_by_budget_full(RbAbilityResolver *self, GameState *g,
                                              int cost_total, const char *cost_total_op,
                                              int *out_remaining, int *out_indices, int max_out) {
    if (!self || !g || !out_indices || max_out<=0) { if(out_remaining) *out_remaining=-1; return 0; }
    int spent = 0;
    for (int i=0;i<self->n_selected_cards;i++) {
        int cid = self->selected_cards[i];
        Card c; if (rb_decode_card_by_index((uint32_t)cid, &c)==0) { spent += c.cost; rb_free_card(&c); }
        else { /* fallback: use 0 cost if not decoded */ }
    }
    int remaining = -1;
    int use_budget = 0;
    if (cost_total >= 0) {
        if (cost_total_op && !strcmp(cost_total_op, "<=")) use_budget = 1;
        else if (!cost_total_op) use_budget = 1; /* Rust: None => is_some() */
        remaining = cost_total - spent;
        if (remaining < 0) remaining = 0;
    }
    if (out_remaining) *out_remaining = remaining;
    int ids[RB_MAX_ZONE]; int n = rb_zone_cards(g, choice_pending_seat(g, 0), "waitroom", ids, RB_MAX_ZONE);
    int out_n = 0;
    for (int i=0;i<n && out_n < max_out;i++) {
        if (use_budget) {
            Card c; if (rb_decode_card_by_index((uint32_t)ids[i], &c)!=0) continue;
            int cost = c.cost; rb_free_card(&c);
            if (cost > remaining) continue;
        }
        out_indices[out_n++] = i;
    }
    return out_n;
}
/* TOMBSTONE (2026-12-29): rb_resolver_filter_discard_by_budget had zero
   callers; callers use rb_resolver_filter_discard_by_budget_full directly. */
