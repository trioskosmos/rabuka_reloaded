/* choice/choice_emit.c — typed ChoiceResult construction/dispatch and prompt
   emission, split out of the 10k-line choice.c along Rust's choice/ modules
   (engine/src/ability/choice/result_handlers.rs + types.rs). */

#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The answer a SelectPosition resume receives is ALWAYS the global stage slot
   (0=left, 1=center, 2=right), the value Rust's ChoiceResult::PositionSelected
   carries as an area name (turn/actions/mod.rs:1433-1477):
     - the card_id answer channel is already that slot (["left","center","right"]
       indexed by it — even when the chosen area is not one of the offered
       options, mod.rs:1462-1474);
     - the indices answer channel is an ORDINAL into the offered position CSV,
       which this ONE translator resolves to the same slot (mod.rs:1444-1461).
   Both channels converge here so the resume path (choice_resume.c
   choice_stage_position_name) has a single key. */
int rb_choice_position_option_count(const RbChoice *ch) {
    if (!ch) return 0;
    if (ch->filtered_indices.n > 0) return ch->filtered_indices.n;
    const char *p = rb_cstr(ch->target);
    if (!p || !p[0]) return 1;
    int n = 1;
    for (; *p; p++) if (*p == ',') n++;
    return n;
}

int rb_choice_position_option_slot(const RbChoice *ch, int ordinal) {
    if (!ch || ordinal < 0) return ordinal;
    if (ch->filtered_indices.n > 0) {
        if (ordinal < ch->filtered_indices.n) return ch->filtered_indices.v[ordinal];
        return ordinal;
    }
    if (!ch->target || !ch->target[0]) return ordinal;
    const char *p = ch->target;
    for (int k = 0; p && *p; k++) {
        const char *comma = strchr(p, ',');
        int len = comma ? (int)(comma - p) : (int)strlen(p);
        while (len > 0 && (*p == ' ' || *p == '\t')) { p++; len--; }
        while (len > 0 && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
        char tokname[32];
        if (len >= (int)sizeof tokname) len = (int)sizeof tokname - 1;
        memcpy(tokname, p, (size_t)len);
        tokname[len] = '\0';
        if (k == ordinal) {
            int area = rb_stage_area_from_str(tokname);
            return area >= 0 ? area : ordinal;
        }
        if (!comma) break;
        p = comma + 1;
    }
    return ordinal;
}

/* R4b: canonical two-channel ChoiceResult builder (mirror of Rust
   engine/src/turn/actions/mod.rs::build_choice_result). Packs the 8-variant
   RbChoiceResult directly from the pending choice's 7-variant RbChoiceVariant. */
void rb_build_choice_result(const RbChoice *ch, int has_card_id, int card_id,
                            const int *indices, int n_indices, RbChoiceResult *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!ch) {
        out->kind = RB_CR_SKIP;
        return;
    }
    int n_clamped = (indices && n_indices > 0) ? n_indices : 0;
    if (n_clamped > RB_MAX_CC_CARDS) n_clamped = RB_MAX_CC_CARDS;
    RbChoiceVariant v = rb_choice_variant(ch);
    switch (v) {
    case RB_CHOICE_VAR_SELECT_AUTO_ABILITY:
        /* SelectAutoAbility ignores card_indices in Rust; card_id None -> 0. */
        out->kind = RB_CR_AUTO_ABILITY;
        out->auto_ability_queue_index = has_card_id ? card_id : 0;
        return;
    case RB_CHOICE_VAR_SELECT_LIVE_SUCCESS: {
        /* Rust turn/actions/mod.rs::build_choice_result_select_live_success:
           the answer is an OPTION index into Choice::SelectLiveSuccess.options,
           and the result carries `options[idx].card_index` (the index into
           live_card_zone.cards). C stores the option->zone-index map in
           filtered_indices (the same list rb_try_take_success_zone_choice
           built the options from). */
        int opt = has_card_id ? card_id
                              : (n_clamped > 0 ? indices[0] : -1);
        int zone_idx = opt;
        if (opt >= 0 && opt < ch->filtered_indices.n)
            zone_idx = ch->filtered_indices.v[opt];
        out->kind = RB_CR_LIVE_SUCCESS;
        out->live_success_card_index = zone_idx;
        return;
    }
    case RB_CHOICE_VAR_SELECT_POSITION:
        if (n_clamped > 0) {
            out->kind = RB_CR_POSITION_SELECTED;
            for (int i = 0; i < n_clamped; i++)
                out->card_indices[i] = rb_choice_position_option_slot(ch, indices[i]);
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_POSITION_SELECTED;
            out->card_indices[0] = card_id;  /* card_id is the global stage slot */
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    case RB_CHOICE_VAR_SELECT_CARD:
        if (n_clamped > 0) {
            out->kind = RB_CR_CARD_SELECTED;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_CARD_SELECTED;
            out->card_indices[0] = card_id;
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    case RB_CHOICE_VAR_SELECT_HEART_COLOR:
    case RB_CHOICE_VAR_SELECT_HEART_TYPE:
        /* Rust pick_heart_option (turn/actions/mod.rs:1281) ignores
           card_indices and reads card_id only, defaulting to option 0; tests
           answer SelectHeartColor through select_indices, so the indices
           channel must not override that default. */
        out->kind = (v == RB_CHOICE_VAR_SELECT_HEART_TYPE) ? RB_CR_HEART_TYPE : RB_CR_HEART_COLOR;
        out->card_indices[0] = (has_card_id && card_id >= 0) ? card_id : 0;
        out->n_card_indices = 1;
        return;
    case RB_CHOICE_VAR_SELECT_TARGET:
    default:
        if (n_clamped > 0) {
            out->kind = RB_CR_TARGET_SELECTED;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_TARGET_SELECTED;
            out->card_indices[0] = card_id;
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    }
}

/* R4b: canonical single dispatch_choice_result mirroring Rust
   engine/src/ability/choice/result_handlers.rs:215-272 in exact arm order. */
static int rb_dispatch_choice_result(GameState *g, const RbChoice *ch,
                                     const RbChoiceResult *cr) {
    if (!g || !cr) return -1;
    if (!ch) return rb_resume_with_choice(g, -1);
    RbChoiceVariant v = rb_choice_variant(ch);

    /* Arm 1: (SelectCard { count: 0, allow_skip: true }, Skip) -> any_number skip */
    if (v == RB_CHOICE_VAR_SELECT_CARD && ch->count == 0 && ch->allow_skip &&
        cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 2: (SelectTarget { target: Order, allow_skip: false }, Skip) */
    if (v == RB_CHOICE_VAR_SELECT_TARGET && !ch->allow_skip &&
        rb_select_target_kind_from_str(rb_cstr(ch->target)) == RB_STK_ORDER &&
        cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 3: (SelectCard, CardSelected) */
    if (v == RB_CHOICE_VAR_SELECT_CARD && cr->kind == RB_CR_CARD_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : -1);
    }
    /* Arm 4: (SelectCard | SelectTarget | SelectPosition | SelectAutoAbility, Skip) */
    if (cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 5 & 6: (SelectTarget, TargetSelected) — AreaSelect + general */
    if (v == RB_CHOICE_VAR_SELECT_TARGET && cr->kind == RB_CR_TARGET_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        int idx = cr->n_card_indices > 0 ? cr->card_indices[0] : -1;
        return rb_resume_with_choice(g, idx);
    }
    /* Arm 7: (SelectPosition, PositionSelected) */
    if (v == RB_CHOICE_VAR_SELECT_POSITION && cr->kind == RB_CR_POSITION_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        int pos = cr->n_card_indices > 0 ? cr->card_indices[0] : -1;
        return rb_resume_with_choice(g, pos);
    }
    /* Arm 8: (SelectHeartColor, HeartColorSelected) */
    if (v == RB_CHOICE_VAR_SELECT_HEART_COLOR && cr->kind == RB_CR_HEART_COLOR) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : 0);
    }
    /* Arm 9: (SelectHeartType, HeartTypeSelected) */
    if (v == RB_CHOICE_VAR_SELECT_HEART_TYPE && cr->kind == RB_CR_HEART_TYPE) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : 0);
    }
    /* Arm 10: (SelectAutoAbility, AutoAbilitySelected) */
    if (v == RB_CHOICE_VAR_SELECT_AUTO_ABILITY && cr->kind == RB_CR_AUTO_ABILITY) {
        return rb_resume_with_choice(g, cr->auto_ability_queue_index);
    }
    /* Arm 11: (SelectLiveSuccess, LiveSuccessSelected) */
    if (v == RB_CHOICE_VAR_SELECT_LIVE_SUCCESS && cr->kind == RB_CR_LIVE_SUCCESS) {
        return rb_resume_with_choice(g, cr->live_success_card_index);
    }
    return -1;
}

/* R4: canonical typed ChoiceResult entry point (engine/src/ability/choice/mod.rs:349). */
int rb_provide_choice_result(GameState *g, const RbChoiceResult *cr) {
    if (!g || !cr) return -1;
    return rb_dispatch_choice_result(g, rb_get_pending_choice(g), cr);
}

/* internal: emit a choice that pauses execution. Called from engine.c handle_action. */
void rb_emit_choice(GameState *g, int actor, RbChoiceKind kind,
                    const char *zone, const char *card_type,
                    int count, int allow_skip, const char *target) {
    /* Close a STALE awaiting stamp first. rb_clear_pending_choice keeps
       RB_QUEUE_AWAITING_CHOICE when an entry is still current (the entry outlives
       the prompt), and rb_queue_pause_for_choice's first line bails on that
       state -- so the NEXT prompt on the same entry was never stamped (its
       choice_player_id stayed from the previous prompt, or empty). Rust cannot
       hold the combination: its state IS the choice, and resume_with_choice
       closes it before the next pause. A genuinely pending choice keeps
       has_pending == 1 and is left alone. */
    /* Re-seat a stale current index BEFORE emitting/pausing. A caller that just
       finished an entry can leave cur == n_entries (e.g. rb_process_player_ability
       increments cur past the last entry, then the live-phase success-replacement
       / success-zone prompt is raised). Without this clamp rb_queue_pause_for_choice
       is skipped (range check) and choice_entry stays -1 (measured soak card
       3137 in p1.success + p2.live). */
    if (g->queue.n_entries > 0 && g->queue.cur >= g->queue.n_entries) {
        RB_DEBUG_LOG( "[EMIT_CUR_CLAMP] cur=%d n=%d -> %d\n",
                g->queue.cur, g->queue.n_entries, g->queue.n_entries - 1);
        g->queue.cur = g->queue.n_entries - 1;
    }
    if (g->queue.state == RB_QUEUE_AWAITING_CHOICE && !g->queue.has_pending)
        g->queue.state = RB_QUEUE_IDLE;
    rb_choice_free(&g->queue.pending);
    /* RbChoice.actor is the C carrier of Rust's choice owner (the seat that
       answers this prompt; Choice::{SelectAutoAbility,SelectLiveSuccess}
       player_id and the entry's choice_player_id in queue.rs). Set it here for
       EVERY emitted prompt, including the inline/no-entry path that never
       reaches rb_queue_pause_for_choice, so the answer path never has to
       guess the seat from mutable queue state. */
    g->queue.pending.actor = actor;
    g->queue.pending.look_owner = -1;
    g->queue.pending.draw_self_id = -1;
    g->queue.pending.kind = kind;
    rb_choice_set_str(&g->queue.pending.zone, zone);
    rb_choice_set_str(&g->queue.pending.card_type, card_type);
    /* Rust's Choice::SelectCard carries the EXACT count: 0 WITH allow_skip is
       the any_number shape (select_card.rs:527 `ctx.count == 0 && ctx.allow_skip`),
       not "one". Flooring to 1 made every `is_any_number` arm in the answer path
       DEAD -- the hand-cost arm (rb_resolver_handle_select_card in
       src/ability/choice/choice_select.c) documents the same floor.
       A non-skippable 0 keeps 0 too: Rust never floors it, and an empty answer to
       it is a legal empty selection, not a skip (handle_select_card takes []).
       The old `allow_skip ? 0 : 1` floor made the jimoai "draw 0 then discard the
       same count" discard prompt ask for ONE card, so a discard happened after
       a zero draw (parity_jidou_move_yell jimoai_draw_0_no_discard).
       Rule 9.6.3.1: a specified count is the number of targets that must be
       chosen when possible. Rule 9.6.3.1.1: a 「〜まで」 prompt is the
       0-inclusive range, which is the shape allow_skip + count 0 stands for. */
    g->queue.pending.count = count > 0 ? count : 0;
    g->queue.pending.allow_skip = allow_skip;
    rb_choice_set_str(&g->queue.pending.target, target);
    g->queue.pending.variant = (uint8_t)rb_choice_variant(&g->queue.pending);
    g->queue.has_pending = 1;
    rb_resolver_set_deferred_eff(g, NULL);
    rb_resolver_look_reset(g);
    /* Also pause the queue so the choice gets proper actor/player_id routing.
       The pause has to run BEFORE the QueueState stamp: its first line is
       `if (g->queue.state == RB_QUEUE_AWAITING_CHOICE) return;`
       (ability_queue.c:275), so stamping first made this call a no-op and the
       entry's choice_player_id was NEVER filled in — a pending choice left
       `queue.state == 3` with `choice_player_id == ""`, where clearing the
       state and re-pausing the same entry immediately yields "p1"/"p2".
       Rust stamps it too: pause_for_choice's "Universal default" arm
       (engine/src/ability/queue.rs:350-358) copies player_id into choice_player_id
       on every pause, and queue.rs:771 asserts it. The queue is
       engine/src/ability/queue.rs.

       Two C-only side effects of the pause are deliberately neutralized, because
       neither exists in Rust — Rust's pause_for_choice only touches
       `state` and `choice_player_id` (queue.rs:303-404):

       (a) Minting a placeholder entry (ability_queue.c:315-327) when there is no
           live entry. rb_emit_choice never minted one — the state stamp used to
           shadow the early return — and a minted placeholder makes n_entries
           outrank the live entry the next resume looks up by `cur`, so the pause
           is skipped unless there IS a live entry to stamp.

       The answerer is the prompt's own Choice.actor, stamped above and copied
       by pause_for_choice; there is no queue.actor relay to restore. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_CHOICE_COPY(ch_heap, &g->queue.pending);
        if (!ch_heap) return;
        ch_heap->actor = actor;
        rb_queue_pause_for_choice(g, ch_heap);
#else
        RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
        rb_choice_copy(&ch, &g->queue.pending);
        ch.actor = actor;  /* ensure actor is set for queue entry routing */
        rb_queue_pause_for_choice(g, &ch);
#endif
    }
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;   /* QueueState FSM (engine/src/ability/queue.rs) */
    if (rb_debug_enabled("RB_CHOICE_DEBUG") && rb_debug_enabled("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[EMIT_CHOICE] kind=%d zone='%s' ct='%s' target='%s' count=%d nf=%d actor=%d\n",
                (int)g->queue.pending.kind, rb_cstr(g->queue.pending.zone),
                rb_cstr(g->queue.pending.card_type), rb_cstr(g->queue.pending.target),
                g->queue.pending.count, g->queue.pending.filtered_indices.n, actor);
    }
}
