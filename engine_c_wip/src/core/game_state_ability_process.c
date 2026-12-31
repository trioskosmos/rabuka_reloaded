/* game_state_ability_process.c — queue drain entry resolution and cost
 * override / per-unit reduction (rb_process_current_ability, rb_pay_cost_with_modify,
 * pca_resolve_entry). Split out of src/core/game_state_abilities.c
 * (mega-file split, R3); mirrors abilities.rs process_current_ability.
 */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>


/* ── Queue drain + resolution loop ──────────────────────────────────── */

/* Resolves the entry at g->queue.cur (cost, then effect). NOT static: the
   Rule 9.5.3.2 answer path needs it. Rust's resume_auto_ability_choice
   (engine/src/turn/actions/mod.rs:1229-1245) promotes the chosen entry and then
   calls process_current_ability() ONCE before re-entering
   process_pending_auto_abilities; rb_resolver_handle_auto_ability_selection
   (src/ability/choice.c:2979) currently omits that call, which is why the
   SelectAutoAbility prompt stays disabled in rb_process_player_abilities
   below. Exported (declared in include/rabuka.h) so that choice.c can make the
   call; it has no caller outside this file yet, so this changes no behaviour.

   The body proper lives in pca_resolve_entry so that the
   `g->activating_card` publish/clear window (defect 2, below) is provably
   closed on EVERY exit path: the wrapper is the only place that touches the
   field, so a future early return added to the body cannot leak it. */
static int pca_resolve_entry(GameState *g, RbQueueEntry *entry, int cid, int aidx,
                             const Ability *ab, int actor);

int rb_process_current_ability(GameState *g) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;

    RbQueueEntry *entry = &g->queue.entries[g->queue.cur];
    if (entry->effect_started) {
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[PCA_SKIP_STARTED] cur=%d n=%d pending=%d card=%d ab=%d\n",
                    g->queue.cur, g->queue.n_entries, g->queue.has_pending,
                    entry->card_id, entry->ability_idx);
        /* An OPEN PROMPT keeps its entry. Advancing past it loses the entry's
           cost for the answer handler: measured h5 (parity_target_player) with
           cur already 1 at answer time, rb_entry_cost() NULL, and the accepted
           2E gate charging nothing. Rust advances current_index only in
           complete_current(), which cannot happen while a choice is waiting. */
        if (!g->queue.has_pending) g->queue.cur++;
        return 0;
    }
    int cid = entry->card_id;
    int aidx = entry->ability_idx;

    if (cid < 0) {
        g->queue.cur++;
        return 0;
    }

    const Ability *ab = rb_card_ability_ref(g, cid, aidx);
    if (!ab) {
        g->queue.cur++;
        return 0;
    }

    /* The seat the trigger enqueued the entry for is authoritative. Rust's
       resolver is constructed per trigger with that player's identity and the
       LiveSuccess/Auto scans pass it explicitly
       (turn/trigger_scan.rs trigger_live_success_abilities(game_state,
       player_id)); nothing re-derives it from where the card physically sits.
       Re-deriving was observably wrong when one card id sits in BOTH seats:
       parity_restriction's live_success_both_sides stages the same live id in
       P1's success zone and P2's live zone, so rb_owner_of_card (player1
       first) answered P1 for P2's own LiveSuccess -- P1 drew 2 more and P2
       never drew. Fall back to the location lookup only when the entry names
       no seat. */
    int actor = -1;
    if (entry->player_id[0] == 'p' &&
        (entry->player_id[1] == '1' || entry->player_id[1] == '2'))
        actor = entry->player_id[1] - '1';
    if (actor < 0) actor = rb_owner_of_card(g, cid);
    /* Rust's resolve_master_id falls back to the activating card's located
       owner (mod.rs:621-638); if the card cannot be located at all, the
       active_player is the only real seat left (there is no queue.actor). */
    if (actor < 0) actor = g->active;
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[PROCESS_CURRENT] cid=%d ab=%d owner=%d pid='%s' use=%d\n",
                cid, aidx, actor, entry->player_id, ab->use_limit);

    /* abilities.rs:1996-1997 — `self.activating_card = card_id` is published
       on ENTRY to process_current_ability, and resolver.rs:1161 re-publishes
       it on entry to resolve_ability. It is NOT a save/restore: the field
       stays published for the WHOLE resolution, across the cost's choice
       round-trip (the manual-activation path mirrors this explicitly, clearing
       at turn/actions/mod.rs:96 and re-publishing the saved value at :1432 so
       a nested `self_cost` leg still sees the activating member), and the
       resolution ENDS by CLEARING it —
         * finish_ability_resolution (resolver.rs:1091) on the success path,
         * the negated arm (abilities.rs:1950 / :1991),
         * and, by omission, every early return in resolve_ability — the next
           process_current_ability unconditionally overwrites the field at
           abilities.rs:1996, including with None when the entry has no card.

       The C never published it here, so every `self_cost` / `exclude_self`
       leg the queue path paid resolved against whatever stale value was lying
       in the field (usually -1); cost.c had to grow a
       `cost_self_activating_card` fallback to the current entry's card to
       paper over the gap. Publish here and clear on the way out: a leaked
       activating_card would make a LATER, unrelated resolution believe it is
       paying its own self-cost (and test_parity_wait_activation.c:503
       asserts the cleared value directly). */
    if (g->pca_depth == 0) g->pca_outer_activating = g->activating_card;
    g->pca_depth++;
    g->activating_card = cid;

    /* abilities.rs:2236-2245 — the post-resolution each_time inputs are read
       off the CURRENT ENTRY *before* complete_current() resets the queue, so
       they are captured here rather than after pca_resolve_entry (which may
       already have advanced g->queue.cur — the declined-optional-cost stop at
       pca_resolve_entry does exactly that). */
    char resolved_trigger[32];
    snprintf(resolved_trigger, sizeof resolved_trigger, "%s", entry->trigger);
    int resolved_card_id = entry->card_id;
    int resolved_optional_cost = entry->optional_cost_result;  /* -1=None 0=false 1=true */
    /* Rust mod.rs:416-420: current_pid = current_entry().map(|e| e.player_id)
       .unwrap_or_default() -- the entry's own player_id. The each_time scan
       treats "p1" as player 1 and every other id (including the empty fallback)
       as player 2 (trigger.rs:1174-1177). */
    int resolved_pid = 1;
    {
        if (rb_seat_from_label(entry->player_id) == 0)
            resolved_pid = 0;
    }

    /* Rust core/game_state/abilities/mod.rs:226-230 clears the resolver's
       `selection.cards` at the START of every resolve_ability pass (including
       when the entry's resolver is reused on the cost->effect Reprocess
       transition), while keeping `selection.moved_cards`. C's global
       `g->selected_cards` was only cleared on fresh-entry setup
       (ability_queue.c:2251), so the cost's picks survived into the effect
       phase: PL!S-pb2-042-L's wait-2 cost left [23490, 23247] in the pool,
       and the following `activate_ability` with `source_card:
       "previous_selected"` fired BOTH members' 登場 abilities instead of
       only the one picked by the activation choice (raising a phantom
       SelectAutoAbility:0 over two standby entries where Rust had the
       chosen member's own cost prompt). Clear here, at the shared
       resolve_ability entry point, so every resolver reuse matches Rust. */
    g->n_selected_cards = 0;

    int res = pca_resolve_entry(g, entry, cid, aidx, ab, actor);

    /* abilities.rs:2293-2316 — the post-resolution each_time arm. It sits in
       the `else` of "did the resolution open a prompt", so a resolution that
       left a choice pending does NOT arm the watchers, and it is gated on
       `resolved_optional_cost != Some(false)` (a declined optional cost did not
       actually run the effect). Rust:

           if resolved_optional_cost != Some(false) {
               if let Some(AbilityTrigger::LiveStart) = resolved_trigger_type {
                   if let Some(cid) = resolved_card_id {
                       self.trigger_each_time_for_member(&current_pid, LIVE_START, cid);
                   }
               } else if let Some(AbilityTrigger::LiveSuccess) = resolved_trigger_type {
                   if let Some(cid) = resolved_card_id {
                       self.trigger_each_time_for_member(&current_pid, LIVE_SUCCESS, cid);
                   }
               }
           }

       rb_trigger_each_time_for_member was a faithful port with ZERO callers,
       so every 自動 watcher that watches a member's 「ライブ開始時/ライブ成功時
       能力が解決したとき」 — the whole ability-resolution-watcher class
       (abilities.rs:1541-1549 effect_is_ability_resolution_watcher) — never
       armed, in either seat. */
    if (!g->queue.has_pending && resolved_optional_cost != 0 &&
        resolved_card_id >= 0) {
        const char *watch = NULL;
        if (!strcmp(resolved_trigger, "ライブ開始時"))       watch = "ライブ開始時";
        else if (!strcmp(resolved_trigger, "ライブ成功時"))  watch = "ライブ成功時";
        if (watch) rb_trigger_each_time_for_member(g, resolved_pid, watch,
                                                   resolved_card_id);
    }

    g->pca_depth--;
    /* Only the outermost resolution clears the field, matching Rust: a nested
       resolution restores the value its caller had published. */
    g->activating_card = (g->pca_depth == 0) ? -1 : g->pca_outer_activating;
    return res;
}

/* ── Queue-path per-unit cost fold ──────────────────────────────────────
   resolver.rs:1396-1487 (adjusted_cost_after_modify + apply_per_unit_cost_
   reduction). Rust reaches this from pay_ability_cost (resolver.rs:1105) on
   EVERY resolution, queue path included; the C had it only in resolver.c,
   reachable only from rb_resolve_ability, so the queue paid the raw cost.

   rb_find_modify_cost is util.c's faithful port of util.rs::find_modify_cost
   (util.c:2027) and rb_cost_energy_count_any is cost.c's port of
   energy_count_any() (cost.c:90). Neither is exported by include/rabuka.h, so
   both are declared with the extern pattern resolver.c:47 already uses. */

/* resolver.rs:1425 per_unit_reduction — (units / per_unit_count.max(1)) * amount. */
static int pca_per_unit_reduction(int total_units, int per_unit_count, int unit_amount) {
    if (per_unit_count < 1) per_unit_count = 1;
    return (total_units / per_unit_count) * unit_amount;
}

/* Where a folded cost's one overwritten value lives. The clone is a stack copy
   whose borrowed STR extra still aliases the decoded ability's strings, so
   redirecting ONE pointer at a local buffer mutates only the clone and frees
   nothing. resolver.c:561-576 mallocs for the same purpose; this avoids the
   allocation and the matching release on a path that can be re-entered. */
typedef struct {
    char value[16];
    int  slot;        /* index rewritten in the clone, or -1 if appended */
} PcaCostOverride;

/* resolver.rs:1449 cost.set_energy_count(Some(n)) — write `n` into the clone's
   readable energy amount. Rust always leaves a readable value behind; the C
   extras table must therefore APPEND the key when it is absent, exactly as
   resolver.c:561-576 does, or the reduction is silently dropped. */
static void pca_set_energy_count(AbilityEffect *cost, PcaCostOverride *ov, int value) {
    snprintf(ov->value, sizeof ov->value, "%d", value);
    if (rbe_energy_count_has(cost)) {
        rbe_energy_count_set_borrowed(cost, ov->value);
        ov->slot = RB_EX_ENERGY_COUNT;
        return;
    }
    /* "energy" is the OTHER wire spelling (cost.c:84-89); overwrite it rather
       than appending a second key, so exactly one amount is readable. */
    if (rbe_energy_has(cost)) {
        rbe_energy_set_borrowed(cost, ov->value);
        ov->slot = RB_EX_ENERGY;
        return;
    }
    rbe_energy_count_set_borrowed(cost, ov->value);
    ov->slot = RB_EX_ENERGY_COUNT;
}

/* resolver.rs:1430-1487 apply_per_unit_cost_reduction. */
static void pca_apply_per_unit_cost_reduction(GameState *g, AbilityEffect *cost,
                                             const AbilityEffect *mod_cost,
                                             PcaCostOverride *ov) {
    /* per_unit_count_any().unwrap_or(1): the DECODED field first, then the
       extra (modifiers.c:755-766 established the same field-first rule for
       per_unit_count). */
    int per_unit_count = 1;
    if (mod_cost->per_unit_count > 0) per_unit_count = mod_cost->per_unit_count;
    else {
        { if (rbe_per_unit_count_has(mod_cost)) {
                per_unit_count = atoi(rbe_per_unit_count_str(mod_cost));
                } }
    }
    if (per_unit_count < 1) per_unit_count = 1;
    /* count.unwrap_or(1) — the typed count, falling back to 1 when absent. */
    int unit = mod_cost->count >= 0 ? mod_cost->count : 1;
    const char *per_unit_type = NULL;
    { if (rbe_per_unit_type_has(mod_cost)) {
            per_unit_type = rbe_per_unit_type_str(mod_cost);
            } }

    if (per_unit_type && !strcmp(per_unit_type, "group_name")) {
        /* distinct_stage_groups("self") — see the note at the call site: Rust's
           "self" never resolves, so this is ALWAYS player 1's stage. */
        int groups = rb_distinct_stage_groups(g, 0);
        int reduction = pca_per_unit_reduction(groups, per_unit_count, unit);
        if (rb_effect_action_type(cost) == RB_ACTION_PAY_ENERGY) {
            int current = rb_cost_energy_count_any(cost);
            if (current < 0) current = 0;
            int next = current - reduction;
            if (next < 0) next = 0;
            pca_set_energy_count(cost, ov, next);
        }
        return;
    }
    if (per_unit_type &&
        (!strcmp(per_unit_type, "success_live_card_zone") ||
         !strcmp(per_unit_type, "success_live_zone") ||
         !strcmp(per_unit_type, "live_card_zone") ||
         !strcmp(per_unit_type, "live_zone")) &&
        rb_effect_action_type(cost) == RB_ACTION_MOVE_CARDS) {
        /* resolver.rs:1463-1474 — the success zone belongs to the queue
           ENTRY's player, defaulting to player 1 (`unwrap_or(gs.player1.id)`). */
        int pl = 0;
        int cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[cur].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                pl = pid[1] - '1';
        }
        int success_len = g->p[pl].success.n;
        int reduction = pca_per_unit_reduction(success_len, per_unit_count, unit);
        int current = cost->count >= 0 ? cost->count : 0;
        int next = current - reduction;
        if (next < 0) next = 0;
        cost->count = next;   /* count is a plain int field: no aliasing */
    }
}

/* resolver.rs:1405-1419 adjusted_cost_after_modify. Returns the clone when a
   per-unit modify_cost applies and sets *folded = 1; otherwise *folded = 0 and
   the caller must pay the ORIGINAL cost (Rust's Option<AbilityEffect>).

   `ov` is supplied by the CALLER because the clone's borrowed extra points
   straight into ov->value: if the buffer died with this frame the clone handed
   back would dangle. `folded` is a per-call out parameter — no file-static
   flag can be shared across nested cost folds. */
static AbilityEffect pca_adjusted_cost_after_modify(GameState *g,
                                                   const AbilityEffect *cost,
                                                   const Ability *ability,
                                                   PcaCostOverride *ov,
                                                   int *folded) {
    AbilityEffect adjusted = *cost;   /* shallow clone; strings stay shared */
    *folded = 0;
    if (!ability || !ability->effect) return adjusted;
    const AbilityEffect *mod_cost = rb_find_modify_cost(ability->effect, NULL, NULL);
    if (!mod_cost) return adjusted;
    /* operation_any() == Some("subtract") && per_unit_any().unwrap_or(false).
       Both are extra reads, matching resolver.c:652-655 exactly. */
    const char *op = NULL;
    int per_unit = 0;
    if (rbe_operation_has(mod_cost)) op = rbe_operation_str(mod_cost);
    if (rbe_per_unit_int(mod_cost) == 1) per_unit = 1;
    if (mod_cost->per_unit > 0) per_unit = 1;
    if (!op || strcmp(op, "subtract") != 0) return adjusted;
    if (!per_unit) return adjusted;
    ov->slot = -1;
    pca_apply_per_unit_cost_reduction(g, &adjusted, mod_cost, ov);
    *folded = 1;
    return adjusted;
}

/* Pay a cost after folding the per-unit modify_cost carried by `effect_tree`
   (the ability's effect). Same fold as pca_adjusted_cost_after_modify, but the
   caller only holds the two decoded subtrees: engine.c's inline activation
   wrapper is [cost, effect] with no Ability at hand. */
int rb_pay_cost_with_modify(GameState *g, int actor, const AbilityEffect *cost,
                            const AbilityEffect *effect_tree) {
    if (!g || !cost) return 1;
    PcaCostOverride ov;
    ov.slot = -1;
    AbilityEffect adjusted = *cost;
    int folded = 0;
    const AbilityEffect *mod_cost = rb_find_modify_cost(effect_tree, NULL, NULL);
    if (mod_cost) {
        const char *op = NULL;
        int per_unit = 0;
        if (rbe_operation_has(mod_cost))
            op = rbe_operation_str(mod_cost);
        if (rbe_per_unit_int(mod_cost) == 1) per_unit = 1;
        if (mod_cost->per_unit > 0) per_unit = 1;
        if (op && !strcmp(op, "subtract") && per_unit) {
            pca_apply_per_unit_cost_reduction(g, &adjusted, mod_cost, &ov);
            folded = 1;
        }
    }
    return rb_pay_cost(g, actor, folded ? &adjusted : cost);
}

/* Body of rb_process_current_ability. g->activating_card is already published
   as the resolving card; the caller clears it on the way out. Owns *ab (freed
   on every path). Returns 1 when the ability ran (or left a prompt open), 0
   when the entry was dropped without running its effect. */
static int pca_resolve_entry(GameState *g, RbQueueEntry *entry, int cid, int aidx,
                             const Ability *ab, int actor) {
    if (rb_debug_enabled("RB_DRAIN_TRACE"))
        fprintf(stderr, "[PCA_ENTRY] cid=%d ab=%d started=%d cost_paid=%d optres=%d pending=%d cur=%d n=%d uses=%d limit=%d cost_act=%d\n",
                cid, aidx, entry->effect_started, entry->cost_paid,
                entry->optional_cost_result, g->queue.has_pending,
                g->queue.cur, g->queue.n_entries,
                rb_ability_uses_used(g, cid, aidx), ab->use_limit,
                ab->cost ? (int)rb_effect_action_type(ab->cost) : -1);

    /* Resolution-time turn-limit gate (Rust ability/gates.rs:89-102, via
       GameState::ability_uses_used). Rust records the use at resolution and
       the entry's `use_limit_recorded` flag makes that record happen exactly
       once per activation (abilities.rs:197-215), so the gate sees 0 uses for
       the activation that is about to run, and a SECOND activation of the same
       「{{ターン1回}}」 ability in the same turn sees 1 and is refused here.
       That is what `use_limit_gate` is for, and it is now reachable on every
       path: the C scans used to spend the use at ENQUEUE and pre-flag the
       entry, which made this gate unreachable for them and let a second
       activation through. That convention is gone (see the note where
       rb_mark_entries_use_limit_recorded used to be defined). */
    if (ab->use_limit > 0 && !entry->use_limit_recorded) {
        if (rb_resolver_use_limit_reached(g, cid, aidx, ab->use_limit)) {
            g->queue.cur++;
            return 0;
        }
    }

    /* resolver.rs:1341-1344 reads `cost_already_paid` BEFORE pay_ability_cost
       runs, because pay_ability_cost is what SETS entry->cost_paid. The Early
       record below is gated on it, so it has to be sampled here too. */
    int cost_already_paid = entry->cost_paid;

    /* resolver.rs:1271-1273 -- `if cost_already_paid { return Ok(()) }`: once
       the answer path has settled the cost, the re-entered entry must not pay
       it a second time. Without this the resumed entry re-ran the cost, an
       already-waited self-cost found no ACTIVE candidate and rb_pay_cost
       returned 0, dropping the entry before its effect (measured:
       PL!-pb1-003-R's paid self-wait lost its energy payoff). */
    if (ab->cost && !cost_already_paid) {
        /* resolver.rs:1090-1112 pay_ability_cost folds a per-unit modify_cost
           into the cost BEFORE paying it:
               let adjusted_cost = self.adjusted_cost_after_modify(gs, cost, ability);
               let cost = adjusted_cost.as_ref().unwrap_or(cost);
               self.pay_cost(gs, cost)?;
           The queue path is the SAME function in Rust — process_current_ability
           (abilities.rs:2083) calls resolver.resolve_ability, so the fold
           applies to every queued resolution. Here it was skipped entirely and
           ab->cost was paid RAW, so a 「コストはグループ名1種類につきE減る」 or
           「成功ライブカード1枚につき…コストを1減らす」 discount never reduced
           anything on the queue path: the whole per-unit cost fold was
           correctly ported into resolver.c and then reachable only from
           rb_resolve_ability, never from the queue.

           One divergence to flag for the resolver.c owner: Rust's
           distinct_stage_groups("self") CANNOT resolve — "self" is neither
           player1.id nor player2.id, so try_player_by_id returns None and
           distinct_stage_groups falls back to `.unwrap_or(&self.player1)`
           (abilities.rs:2816-2836), i.e. ALWAYS player 1. The C reproduces that
           fallback here (seat 0) for faithfulness. resolver.c:604 instead passes
           `g->active`, so the two folds disagree whenever the acting player is
           player 2. This is a Rust bug faithfully ported, not a C divergence;
           reconciling it means deciding whether to fix Rust. */
        PcaCostOverride cost_ov;
        cost_ov.slot = -1;
        int has_fold = 0;
        AbilityEffect folded = pca_adjusted_cost_after_modify(g, ab->cost, ab, &cost_ov, &has_fold);
        if (!rb_pay_cost(g, actor, has_fold ? &folded : ab->cost)) {
            g->queue.cur++;
            return 0;
        }
        /* The queue's entry stack is realloc-grown; paying a cost can enqueue
           watchers and move it. Re-derive `entry` before writing to it below. */
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            entry = &g->queue.entries[g->queue.cur];
        /* resolver.rs:1615-1617 -- `if handle_pending_choice(...) { return Ok(()) }`
           sits between pay_ability_cost and run_ability_effect. When the COST
           itself opened a prompt (a wait-cost member selection, an optional
           pay/skip gate), Rust returns WITHOUT running the effect, and
           run_ability_effect's effect_started stamp (resolver.rs:1234-1246,
           gated on `is_paid`) is never reached.

           The C fell through. The pay answer had already stamped
           entry.cost_paid (cost.c:2401-2404 mirrors handlers.rs:1462-1471), so
           the pending arm below read `is_paid` as TRUE on a COST prompt and
           stamped effect_started. The answer then completed the cost and the
           entry read as started, so the effect never ran: measured on
           parity_state_per_card D (鬼塚夏美's optional wait cost: the
           opponent wait target was never put to wait).

           Leave the entry OPEN for the answer path to re-enter it
           (cost_already_paid short-circuits the second payment), and keep the
           ability tree alive across the prompt exactly like the pending arm
           below does. */
        if (rb_has_pending_choice(g)) {
            rb_resolver_publish_activation(g, ab);
            return 1;
        }
    }

    /* gates.rs:300-310 UseLimitPhase::Early, called from resolver.rs:1353 —
       BETWEEN pay_ability_cost and the post-cost gates, i.e. BEFORE the effect
       ever runs:

           if cost_already_paid || resolver.awaiting.choice.is_some()
               || is_conditional_optional || is_optional_effect { return; }
           let can_activate = ability.effect.as_ref()
               .is_none_or(|e| resolver.can_activate_effect(gs, e));
           if can_activate { gs.record_ability_use(*key); }

       This is the record the whole turn-limit scheme is built around, and the C
       had NO equivalent on this path. Without it the only two records on the
       function were the post-cost-gate decline arm below and one AFTER
       rb_execute_effect_ex, so for the whole duration of the effect the ability
       still looked unused. rb_execute_effect_ex re-enters the post-resolution
       scan (rb_process_player_abilities), that scan asks
       ability_has_remaining_uses, sees 0 uses, and enqueues the SAME ability a
       second time — which is exactly the "blade 4 instead of 2" regression
       recorded in src/test_game.c. Rust does not have that window because its
       Early record lands before execute_effect.

       It is placed AFTER the resolution-time gate above, so the gate still sees
       0 uses for the activation about to run, and it is a no-op for an entry
       that arrives with its use already spent on an EARLIER pass of the same
       activation — rb_record_ability_use early-returns on a set flag, which is
       what makes the second phase of one activation free. */
    /* The `is_none_or` detail matters: Rust writes
           ability.effect.as_ref().is_none_or(|e| can_activate_effect(gs, e))
       so an ability with NO effect at all still records, because "there is
       nothing that could fail to activate" is vacuously true. The C must not
       read that as "an ability with no effect does not record": a cost-only
       「{{ターン1回}}」 ability would keep its use forever. */
    int early_can_activate = !ab->effect || rb_can_activate_effect(g, actor, ab->effect, cid);
    int early_excluded = ab->effect &&
        (ab->effect->is_optional ||
         rb_effect_action_type(ab->effect) == RB_ACTION_CONDITIONAL_ON_OPTIONAL);
    if (ab->use_limit > 0 && !entry->use_limit_recorded && cid >= 0 &&
        !cost_already_paid && !g->queue.has_pending &&
        !early_excluded && early_can_activate) {
        rb_record_ability_use(g, cid, aidx);
        entry->use_limit_recorded = 1;
    }

    /* POST_COST_GATE — optional_cost_skip_gate. Rust puts it in
       POST_COST_GATES (gates.rs:258, body gates.rs:195-213) and runs them at
       resolver.rs:1193-1199, i.e. AFTER pay_ability_cost but only once the
       cost's own choice round-trip is over: the handle_pending_choice at
       resolver.rs:1181-1182 returns Ok(()) while a prompt is still open, and
       the gate is not reached until the resume re-enters resolve_ability.
       That ORDER is load-bearing —

         * a still-open prompt means the pay/skip verdict is not in yet
           (optional_cost_result is still None / -1 in C), and
         * a stop here would strand that prompt with an entry the caller
           already considers finished.

       So the gate is only consulted once has_pending is clear. When it fires
       the gate body is `entry.effect_started = true` followed by a Stop
       (gates.rs:206-209), which resolve_ability turns into Err(reason)
       (resolver.rs:1196-1199); process_current_ability answers Err with
       complete_current() + clear_effect_tracking() and returns
       (abilities.rs:2043-2052) — the entry is FINISHED, never re-resolved.
       The verdict is read straight off the entry exactly as the gate reads
       it; no cost.c latch is needed because this path always has a current
       entry, unlike engine.c's inline 登場 loop which owns none at all.

       Symptom: PL!-bp3-007-R (cost = move_cards hand->discard count=2
       optional) on an empty hand. cost.c auto-declines and correctly sets
       cost_paid=1 / optional_cost_result=0; the C then ran the effect anyway
       and opened the look prompt. Rust opens no prompt at all. */
    if (!g->queue.has_pending && entry->optional_cost_result == 0) {
        entry->effect_started = 1;
        /* record_use_limit(Early) runs at resolver.rs:1353 — BEFORE the
           post-cost gates — while the Final recording at resolver.rs:1390 is
           unreachable after this stop. So a declined optional cost still
           CONSUMES the activation's use, unless the effect is
           conditional_on_optional / optional or cannot activate
           (gates.rs:301-310). The Early record added above runs the very same
           test at the very same point, so on every ordinary decline it has
           already spent the use and this block is a no-op. It is kept because
           the Early record additionally requires `!cost_already_paid`, and this
           one does not: an entry whose cost was paid in an earlier pass and
           then declined still owes the record, exactly as Rust's
           record_ability_use does from any branch point (abilities.rs:202-215). */
        if (ab->use_limit > 0 && !entry->use_limit_recorded && ab->effect &&
            !ab->effect->is_optional &&
            rb_effect_action_type(ab->effect) != RB_ACTION_CONDITIONAL_ON_OPTIONAL &&
            rb_can_activate_effect(g, actor, ab->effect, cid)) {
            rb_record_ability_use(g, cid, aidx);
            entry->use_limit_recorded = 1;
        }
        /* The stop leaves the entry DONE, not pending: complete_current()
           (abilities.rs:2049). effect_started alone stops
           rb_drain_ability_queue re-running it but would leave the entry
           "available" to the owner-scoped drain. */
        entry->completed = 1;
        g->queue.cur++;
        return 0;
    }

    /* Whether a prompt was ALREADY open when the effect was about to run --
     * Rust cannot conflate the two, this C can. See the note on the
     * `!pending_before_effect` term below. */
    int pending_before_effect = rb_has_pending_choice(g);

    /* resolver.rs:1207-1210, the FIRST of the two `cost_paid` writes, the one
     * that is NOT gated on `ability.cost`, and the one this port was missing:
     *
     *     if !cost_already_paid {
     *         if let Some(entry) = gs.ability_queue.current_entry_mut() {
     *             entry.cost_paid = true;
     *         }
     *         ... the weakened use-limit record ...
     *     }
     *
     * It lives INSIDE run_ability_effect's pending arm, so `ability.cost.is_some()`
     * is NOT part of its condition -- the other write, resolver.rs:1368-1373, is
     * the one that carries that term, and it sits BEFORE the effect runs and so
     * cannot fire for a prompt the EFFECT raised.
     *
     * This is the line the deck-order re-fire was waiting on, and its absence is
     * why every attempted fix on that defect was net zero:
     *
     *   - `is_paid` at resolver.rs:1237-1241 reads `entry.cost_paid`. With this
     *     write missing, that read was 0 for a costless ability, so the
     *     `effect_started` stamp never landed.
     *   - rb_drain_ability_queue then scanned the entry with
     *     `started=0 completed=0` and RE-EXECUTED the whole sequential, raising a
     *     SECOND deck-order prompt over cards already placed on the deck.
     *   - MEASURED on parity_search_reorder's six nozomi cases
     *     (PL!-bp6-016-N, ライブ成功時「デッキの上からカードを3枚見る。それらを
     *     好きな順番でデッキの上に置く。」, the needs_order arm at
     *     move/mod.rs:3139-3149): two `begin`s per case,
     *     `the looked_at pool is emptied (got 3 expected 0)` x6, and a deck
     *     missing the three cards the first prompt had already put there.
     *
     * The ability has NO cost of its own (the ライブ成功時 text is the whole
     * `ability` string; the member's play cost is not part of it), so the
     * cost-gated write at resolver.rs:1368-1373 can never fire for it --
     * which is why an `is_paid`-faithful stamp ALONE measured as a no-op, and
     * why stamping the entry UNCONDITIONALLY was the wrong shape: Rust's
     * condition really is `!cost_already_paid`, and that term is load-bearing
     * (a cost already paid on an earlier pass must not re-stamp).
     *
     * Placement is Rust's: inside the `!cost_already_paid` block that also
     * carries the weakened use-limit record, i.e. before the effect runs. Rust
     * writes through `current_entry_mut()`; `entry` is that same entry here
     * (g->queue.cur is published before this function is entered) and
     * rb_execute_effect_ex has not run yet, so nothing can have re-entered the
     * queue and moved it.
     *
     * `!pending_before_effect` is the C's stand-in for a structural fact Rust has
     * and the C does not: handle_pending_choice (resolver.rs:1375) returns Ok(())
     * while the COST's own prompt is open, so run_ability_effect — and with it
     * this whole :1201-1248 tail — is never reached on that path. The C has ONE
     * `if (rb_has_pending_choice(g))` arm covering both, so a cost prompt and an
     * effect prompt have to be told apart by hand. MEASURED without this term:
     * parity_cce_gaps 88 -> 110, twenty-two new failures, every one of them an
     * ability whose COST opens the prompt (wait-state member selection, discard
     * costs, retrieve-a-live costs) whose effect then never ran because
     * effect_started had been stamped on the cost-side entry. */
    if (!pending_before_effect && !cost_already_paid)
        rb_queue_mark_entry_cost_paid(g, g->queue.cur);

    if (ab->effect) {
        if (!rb_can_activate_effect(g, actor, ab->effect, cid)) {
            g->queue.cur++;
            return 0;
        }
        /* Single native AST body executor. */
        rb_execute_effect_ex(g, actor, ab->effect, cid);
        /* Effect execution can enqueue watchers and realloc the entry stack;
           re-derive `entry` before the writes below. */
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            entry = &g->queue.entries[g->queue.cur];
    }

    /* resolver.rs:1201-1233 — run_ability_effect's two exits, and they are NOT
       the same record.

         Ok(false) -- the effect applied and left no prompt. The caller
             (`if self.run_ability_effect(..)? { return Ok(()) }` at :1381-1384)
             falls through to record_use_limit(Final) at :1390, which is
             gates.rs:321-333: `cost_already_paid && is_conditional_optional ||
             can_activate`.

         Ok(true) -- the effect left a prompt open. Rust returns at :1382 and the
             Final record is UNREACHABLE. The record for this case is the Pending
             one INSIDE run_ability_effect (resolver.rs:1207-1232), and it is
             deliberately WEAKER: it is skipped for a conditional_on_optional
             effect and for an optional effect's position prompt, because in both
             cases the player has not committed yet and may still decline.

       The C had ONE record placed before the `if (g->queue.has_pending) return 1`,
       so an effect that opened the `conditional_optional` gate spent the use on
       the opening pass — the pass on which Rust spends nothing. MEASURED on
       test_parity_bp7's Q233 case (PL!SP-bp5-005-{AR,P,R＋,SEC}, 自動/1回,
       「E 支払ってもよい」): after the SKIP answer the C read
       `ability_uses_used == 1` where the Rust twin asserts 0
       (hazuki_activate_discard_per_liella_member_blade_test.rs:144), and the
       SECOND trigger in the same turn was then dropped by the resolution gate
       above, so its prompt never opened (Rust :158). Splitting the record is
       what makes the decline leave the use unspent, exactly as Rust does. */
    if (g->queue.has_pending) {
        /* resolver.rs:1207-1232, `skip_use_limit` inline. The C cannot see the
           prompt's target string, so the `position|destination` half of the test
           is taken as the whole optional case — the conservative direction, and
           the one Rust takes for an optional effect anyway. */
        if (ab->use_limit > 0 && !entry->use_limit_recorded && !cost_already_paid &&
            !(ab->effect &&
              rb_effect_action_type(ab->effect) == RB_ACTION_CONDITIONAL_ON_OPTIONAL) &&
            !(ab->effect && ab->effect->is_optional)) {
            rb_record_ability_use(g, cid, aidx);
            entry->use_limit_recorded = 1;
        }
        /* resolver.rs:1234-1246, verbatim — the stamp that makes the re-fire
         * impossible, and the reason the two writes above are not one:
         *
         *     // Mark effect as started when a pending choice comes from effect
         *     // execution (not cost). This prevents RWC from re-entering the
         *     // ability after the effect's choice resolves.
         *     let is_paid = cost_already_paid
         *         || gs.ability_queue.current_entry().is_some_and(|e| e.cost_paid);
         *     if is_paid {
         *         if let Some(entry) = gs.ability_queue.current_entry_mut() {
         *             entry.effect_started = true;
         *         }
         *     }
         *
         * Both terms read, so this depends on the `cost_paid = true` write at
         * resolver.rs:1207-1210 above; neither line alone is enough, which is
         * exactly why every earlier attempt at this defect was net zero:
         *   - with only this stamp, `is_paid` was false for a costless ability
         *     (entry.cost_paid still 0);
         *   - with only the cost_paid write, nothing consumed it.
         *
         * The `is_paid` GATE is Rust's and is load-bearing: a prompt raised
         * while the COST is still being paid must leave the entry un-stamped,
         * because the answer path has to re-enter and run the effect then. An
         * unconditional stamp here is a large measured regression (it stamps the
         * cost-side entries too), and `pca_resolve_entry` is the site the drain's
         * own twin at ability_queue.c:1667-1670 does NOT cover: the drain reaches
         * that copy only when IT executed the effect, this arm is reached when
         * pca_process_current_ability did.
         *
         * MEASURED effect of adding both, parity_search_reorder's six nozomi
         * cases (PL!-bp6-016-N): `the looked_at pool is emptied (got 3 expected
         * 0)` x6 -> 0, and the deck-order assertion 6x -> 0. What the stamp
         * prevents, concretely: rb_resolver_clear_choice_state_and_resume
         * (choice.c:445-451) ends in rb_drain_ability_queue, which used to scan
         * the entry with `started=0 completed=0` and RE-EXECUTE the whole
         * sequential — a SECOND deck-order prompt over cards already on the deck.
         *
         * The entry is re-derived from `g->queue.cur` rather than through the
         * `entry` pointer, for the reason ability_queue.c:1060-1070 gives:
         * rb_execute_effect_ex may re-enter the queue, and Rust's
         * `current_entry_mut()` is exactly that indirection. */
        if (cost_already_paid || entry->cost_paid) {
            int ci = g->queue.cur;
            if (ci >= 0 && ci < g->queue.n_entries)
                g->queue.entries[ci].effect_started = 1;
        }
        /* ── LIFETIME FIX (use-after-free). THE ABILITY MUST OUTLIVE THE PROMPT
           IT RAISED. ────────────────────────────────────────────────────────
        `g->queue.resume_eff` is an ALIAS into `ab->effect`'s tree: every
        producer (look.c:474/:527/:685/:1105/:1200/:1644, draw.c:541/:704/:730/
        :783/:974, move.c:730, move_missing.c:357/:419, misc.c:1410,
        state.c:1637, ability_effects.c:185/:382) parks the AbilityEffect node
        it is executing. The prompt raised here is answered AFTER this function
        returns, and every one of those readers dereferences that alias again on
        the answer path (choice.c:3009/:3045/:3250/:3395/:3615/:4026/:4290/
        :4481/:4507/:4511/:4535/:4650, look.c:813/:918, ability_queue.c:922-924).

        The bare `rb_free_ability(ab)` that stood here freed that tree on the
        very pass that opened the prompt, so `saved_eff` in
        rb_resume_with_choice_indices_internal (choice.c:5027) was a dangling
        pointer from that moment on.

        MEASURED (RB_UAF_TRACE instrumentation on parity_cce_gaps, cid=2639
        = PL!N-bp3-028-L, resume_mode=2 / RB_CHOICE_SELECT_CARD, 7 hits in one
        run), the same node read across this free:

            before: action=select_cards destination=deck_top extra_n=2
                    text=1枚までをデッキの上に置き、残りを控え室に置く
                    extra[0] k=discard_remaining v=true
                    extra[1] k=max v=true
            after:  action=<garbage>  destination=deck_top (survives BY LUCK)
                    text=<garbage>
                    extra[0] k=<garbage> v=<garbage>
                    extra[1] k=<garbage> v=true

        It survives EXACTLY ONE prompt; there is no second pass.

        RUST'S MODEL, WHICH IS THE FIX. resolve_ability's pending arm
        (engine/src/ability/resolver.rs:1381-1384) returns Ok(()) WITHOUT
        reaching finish_ability_resolution (resolver.rs:1391), and
        `self.session.current_ability = None` lives ONLY inside
        finish_ability_resolution (resolver.rs:1257). So the `Arc<Ability>` the
        prompt's answer path still reads — via
        `gs.current_ability_source_card_id()` (choice.rs:272/:1640/:1670/:1919,
        cost/handlers.rs:835/:1281, effects/look.rs:376/:1176/:1238) and
        `session.current_ability` (gates.rs:100/:159, resolver.rs:999/:1006) —
        SURVIVES the round-trip. Rust can free its local because it is an Arc and
        the session holds a second reference; C has no refcount, so the C
        equivalent is to DEFER the free until the prompt closes.

        The deferral slot already exists and already has a drain:
        `RbResolverState.trees.activation`, populated by
        rb_resolver_publish_activation (engine.c, ability_queue.c, cost.c) and
        released by rb_resolver_clear_activation on the choice tail.
        This block is the SAME protocol, byte for byte, applied to the path
        rb_drain_ability_queue already had it on (ability_queue.c:1672-1679) —
        pca_resolve_entry is the sibling that was missing it.

        The transfer must be TOTAL (ability_queue.c:1316-1322): the local is
        memset before the release, so rb_free_ability frees nothing and full_text
        / triggers / triggerless_text / cost / effect have exactly one owner.
        Copying the struct and nulling only cost/effect — the shape that was
        there before rb_drain_keep_alive was written — double-frees the strings. */
        /* NEGATIVE CONTROL for tools/alias_probe.c (never defined by the build; the
           probe's runner passes -DRB_ALIAS_PROBE_NEGATIVE_CONTROL and
           recompiles this file fresh). It restores the pre-2026-10-04 body --
           free the ability on the pass that opened the prompt -- so the probe
           can be shown to go NON-ZERO. See ALIAS_PROBE.md. */
#ifdef RB_ALIAS_PROBE_NEGATIVE_CONTROL
        rb_free_ability((Ability *)ab);
        return 1;
#endif
        rb_resolver_publish_activation(g, ab);
        return 1;
    }

    /* gates.rs:321-333 UseLimitPhase::Final, reached only when the effect ran to
       completion with nothing left open. */
    if (ab->use_limit > 0 && !entry->use_limit_recorded) {
        rb_record_ability_use(g, cid, aidx);
        entry->use_limit_recorded = 1;
    }

    g->queue.cur++;
    return 1;
}
