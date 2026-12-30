/* rules.c — C storage and executors for the Rust effect modules that keep
 * per-resolution side state:
 *
 *   restriction.rs  wait immunity and cannot-live/cannot-activate flags
 *   reyell.rs       execute_perform_yell
 *   replacement.rs  replacement-effect registration and application
 *   choice.rs       conditional choice / choice-repeat state
 *
 * Rust keeps these on GameState / the resolver entry. Where the C GameState
 * has no field yet they live in the per-GameState RbRulesState table below,
 * owned here and reached through the rb_rules_* accessors.
 */

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "rabuka_internal.h"
#include "../group_names.h"

/* Rust `GameState::wait_immune_members: Vec<(i16, PlayerId)>`. */
typedef struct {
    int  member_id;
    int  owner_pl;
} RbRulesWaitImmune;

/* Rust `GameState::replacement_effects[i].replacement_effects: Vec<AbilityEffect>`.
   RbReplacementEffect has no body field, so registered bodies are parked here. */
typedef struct {
    AbilityEffect *body;
} RbRulesReplacementBody;

typedef struct RbRulesState {
    const GameState *owner;

    /* restriction.rs */
    int cannot_activate_members[2];
    int cannot_live_players[2], cannot_live_turn[2], cannot_activate_turn[2];
    RbRulesWaitImmune *wait_immune;
    int n_wait_immune, cap_wait_immune;
    /* constant half of 「相手の効果によってはウェイトしない」, rebuilt per
       constant pass (modifiers.rs) and stored separately like Rust. */
    RbRulesWaitImmune *constant_wait_immune;
    int n_constant_wait_immune, cap_constant_wait_immune;

    /* choice.rs / required_hearts.rs */
    int *changed_state_members;
    int n_changed_state_members, cap_changed_state_members;
    char *conditional_choice;
    int choice_repeats_remaining;   /* -1 = None */

    /* replacement.rs */
    int replacement_index;          /* -1 = None */
    AbilityEffect *replacement_source;
    int resolving_replacement;
    RbRulesReplacementBody *replacement_body;
    int n_replacement_body, cap_replacement_body;
    struct RbRulesState *next;
} RbRulesState;

/* Grow a heap-owned typed array in the per-GameState table (no fixed-capacity
   truncation; Rust uses SmallVec/Vec for every one of these). */
static int r_reserve(void **arr, int *cap, int used, int need, size_t elem)
{
    if (need <= *cap) return 1;
    int nc = *cap > 0 ? *cap : 8;
    while (nc < need) {
        if (nc > 0x3FFFFFFF) return 0;
        nc *= 2;
    }
    void *np = rb_malloc((size_t)nc * elem);
    if (!np) return 0;
    if (*arr && used > 0) memcpy(np, *arr, (size_t)used * elem);
    if (*arr) rb_free(*arr);
    *arr = np;
    *cap = nc;
    return 1;
}

static int r_wait_immune_push(RbRulesWaitImmune **arr, int *n, int *cap,
                              int member_id, int owner_pl, int dedupe_with_owner)
{
    for (int i = 0; i < *n; i++) {
        if ((*arr)[i].member_id != member_id) continue;
        if (!dedupe_with_owner || (*arr)[i].owner_pl == owner_pl) return 0;
    }
    if (!r_reserve((void **)arr, cap, *n, *n + 1, sizeof(**arr))) return 0;
    (*arr)[*n].member_id = member_id;
    (*arr)[*n].owner_pl = owner_pl;
    (*n)++;
    return 1;
}

/* One heap node per live GameState; released by rb_rules_forget so the node
   can be reused by a later GameState without stale side tables. */
#ifndef RB_REMOTE
#define RB_REMOTE
#endif
static RB_REMOTE RbRulesState rb_rules_fallback;
static RbRulesState *rb_rules_head = NULL;

static void rb_rules_clear_fields(RbRulesState *s)
{
    RbRulesState *next = s->next;
    if (s->replacement_source) rb_effect_free(s->replacement_source);
    for (int i = 0; i < s->n_replacement_body; i++)
        if (s->replacement_body[i].body) rb_effect_free(s->replacement_body[i].body);
    if (s->wait_immune) rb_free(s->wait_immune);
    if (s->constant_wait_immune) rb_free(s->constant_wait_immune);
    if (s->changed_state_members) rb_free(s->changed_state_members);
    if (s->replacement_body) rb_free(s->replacement_body);
    if (s->conditional_choice) rb_free(s->conditional_choice);
    memset(s, 0, sizeof(*s));
    s->next = next;
    s->choice_repeats_remaining = -1;
    s->replacement_index = -1;
}

static RbRulesState *rb_rules_state(GameState *g)
{
    if (!g) return &rb_rules_fallback;
    for (RbRulesState *s = rb_rules_head; s; s = s->next)
        if (s->owner == (const GameState *)g) return s;
    RbRulesState *s = NULL;
    for (RbRulesState *t = rb_rules_head; t; t = t->next)
        if (!t->owner) { s = t; break; }
    if (!s) {
        s = (RbRulesState *)rb_malloc(sizeof(*s));
        if (!s) return &rb_rules_fallback;
        memset(s, 0, sizeof(*s));
        s->next = rb_rules_head;
        rb_rules_head = s;
        s->choice_repeats_remaining = -1;
        s->replacement_index = -1;
    }
    rb_rules_clear_fields(s);
    s->owner = g;
    return s;
}

/* Drop every side table belonging to `g` (called from the reset path). */
void rb_rules_forget(GameState *g)
{
    for (RbRulesState *s = rb_rules_head; s; s = s->next)
        if (s->owner && s->owner == (const GameState *)g) { rb_rules_clear_fields(s); break; }
}

/* ==========================================================================
   1. Small local helpers
   ========================================================================== */

/* Does card_id match ANY comma-separated group name? An absent/empty list
   constrains nothing (Rust's empty Vec short-circuits). */
static int r_group_csv_matches(int card_id, const char *csv)
{
    return rb_card_matches_group_csv_or_empty(card_id, csv);
}

/* Rust `gs.resolve_target_player(target)` -> player slot 0/1. */
static int r_player(int actor, const char *target)
{
    return rb_target_player_index(target, actor == 0 ? "p1" : "p2");
}

/* Rust `self.player_prefix(gs)` -> "p1" / "p2". */
static void r_player_prefix(const GameState *g, int actor, char *out, size_t n)
{
    (void)actor;
    if (!g) { snprintf(out, n, "%s", "p1"); return; }
    snprintf(out, n, "%s", rb_gsc_player_prefix_id(g));
}

/* Rust `gs.push_rule_log_fmt(...)`. */
static void r_log_effect(GameState *g, int actor, const char *key, const char *fmt, ...)
{
    char body[192];
    va_list ap;
    if (!g) return;
    va_start(ap, fmt);
    vsnprintf(body, sizeof(body), fmt, ap);
    va_end(ap);
    char act_name[192];
    act_name[0] = 0;
    if (g->activating_card >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)g->activating_card, &c)) {
            snprintf(act_name, sizeof(act_name), "%s", c.name ? c.name : "");
            rb_free_card(&c);
        }
    }
    char pp[16];
    r_player_prefix(g, actor, pp, sizeof(pp));
    char msg[512];
    snprintf(msg, sizeof(msg), "%s %s: %s", pp, act_name, body);
    rb_log_push_verdict(msg, key, 1);
}

static void r_mark_replacement_applied(GameState *g, int idx)
{
    if (!g || idx < 0 || idx >= g->n_replacement_effects) return;
    g->replacement_effects[idx].applied_this_event = 1;
}

/* ==========================================================================
   2. choice.rs — per_card_choice_repeats
   ========================================================================== */

/* choice.rs:292 per_card_choice_qualifying -- fail-closed target resolution
   (unresolvable target counts 0). */
int rb_rules_per_card_choice_qualifying(GameState *g, int actor, const AbilityEffect *e)
{
    (void)actor;
    if (!g || !e) return 0;
    int pl = rb_resolve_target_player(g, rb_effect_target_name(e));
    if (pl < 0 || pl > 1) return 0;
    const char *zone = RBE_ANY_STR_2(e, location, per_unit_type);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, cf_heap);
    if (!cf_heap) return 0;
#define cf (*cf_heap)
#else
    RbCardFilter cf;
#endif
    rb_effect_filter_from_effect(e, &cf);
    int qualifying = rb_resolve_per_unit_count(g, pl, zone, cf.card_type,
                                               cf.has_group ? cf.group : NULL,
                                               rbe_state_str(e),
                                               g->activating_card);
#ifdef RB_PROFILE_TIGHT
#undef cf
#endif
    return qualifying;
}

/* choice.rs:269 per_card_choice_repeats */
int rb_rules_per_card_choice_repeats(GameState *g, int actor, const AbilityEffect *e)
{
    if (!g || !e) return 0;
    if (!rbe_per_unit_bool(e) && !e->per_unit) return 0;
    int qualifying = rb_rules_per_card_choice_qualifying(g, actor, e);
    int per = e->per_unit_count > 0 ? e->per_unit_count : 1;
    if (per < 1) per = 1;
    int offerings = qualifying / per;
    if (offerings > 0) offerings -= 1;   /* the pending prompt is the first */
    return offerings > 0 ? offerings : 0;
}

/* ==========================================================================
   3. reyell.rs — execute_perform_yell
   ========================================================================== */

/* Rust `Player::refresh()` for the yell path (mirror live.c rb_yell_refresh_deck). */
static int r_refresh_deck_collect(GameState *g, int pl, int *out, int *n_out, int cap)
{
    RbPlayer *p = &g->p[pl];
    if (p->deck.n > 0 || p->discard.n == 0) return 0;
    /* reyell.rs:180-208: record the waitroom ids before the refresh so the
       caller can publish waitroom->main_deck movement events. */
    if (out && n_out) {
        for (int i = 0; i < p->discard.n && *n_out < cap; i++)
            out[(*n_out)++] = p->discard.cards[i];
    }
    rb_shuffle(p->discard.cards, p->discard.n);
    int count = p->discard.n;
    if (count > RB_MAX_ZONE - p->deck.n) count = RB_MAX_ZONE - p->deck.n;
    for (int i = 0; i < count; i++) p->deck.cards[p->deck.n++] = p->discard.cards[i];
    p->discard.n -= count;
    p->deck_refreshed_this_turn = 1;
    rb_deck_refresh_mark_pending(g, pl);
    return count > 0;
}

/* reyell.rs:69 execute_perform_yell — the re-yell count -> repeated
   draw-and-reveal -> shared icon harvest -> immediate draws. Rules
   8.3.12-8.3.15 and 10.2.1 (refresh mid-draw). */
void rb_rules_execute_perform_yell(GameState *g, int actor, const AbilityEffect *e)
{
    if (!g || !e) return;
    int count;
    if (rbe_per_unit_bool(e) || e->per_unit) {
        int divisor = e->per_unit_count > 0 ? e->per_unit_count : 1;
        if (divisor < 1) divisor = 1;
        const char *pus = rbe_per_unit_source_str(e);
        int units;
        if (pus && !strcmp(pus, "previous_moved_cards")) {
            /* reyell.rs:95-103: sum the costs in Selection.moved_cards. */
            int total_cost = 0;
            int nm = rb_resolver_moved_count(g);
            const int16_t *moved = rb_resolver_moved_cards(g, NULL);
            for (int i = 0; moved && i < nm; i++) {
                if (moved[i] < 0) continue;
                Card c;
                if (rb_decode_card_by_index((uint32_t)moved[i], &c)) {
                    total_cost += c.cost;
                    rb_free_card(&c);
                }
            }
            units = total_cost / divisor;
        } else {
            /* reyell.rs:104-116: count the target seat's revealed pool through
               the effect's CardFilter. Scoped reveals fail closed on an
               unrecorded owner (-1), matching revealed_cards_for_seat. */
            const char *target = rb_effect_target_name(e);
            int master = rb_resolve_master_id(g);
            int scope = rb_target_player_index(target, master == 1 ? "p2" : "p1");
            int ids[RB_MAX_REVEALED_CARDS];
            int nids = 0;
            for (int i = 0; i < g->n_revealed && i < RB_MAX_REVEALED_CARDS; i++) {
                if (scope >= 0 && rb_revealed_owner_at(g, i) != scope) continue;
                ids[nids++] = g->revealed_cards[i];
            }
            RbCardFilter cf;
            memset(&cf, 0, sizeof(cf));
            rb_effect_filter_from_effect(e, &cf);
            units = rb_count_matching_filter(&cf, ids, nids) / divisor;
        }
        int cap = rb_effect_repeat_limit_any(e);
        if (cap >= 0 && units > cap) units = cap;
        count = units;
    } else if (rbe_dynamic_count_str(e) || rbe_reference_str(e) ||
               rbe_base_reference_str(e) || rbe_count_type_str(e)) {
        count = rb_effect_count(g, actor, g->activating_card, e, 0);
    } else {
        count = rb_effect_count_or(e, 1);
    }

    int pl = r_player(actor, rb_effect_target_name(e));

    /* set_blade_type recolouring for the performing player, identical to the
       primary yell path in player_perform_live. */
    int override_color = -1;
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = g->p[pl].stage[s];
        if (cid < 0) continue;
        int bt = rb_mods_get_blade_type(&g->mods, cid);
        if (bt >= 0) { override_color = rb_blade_color_to_heart(bt); break; }
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, all_drawn, RB_MAX_ZONE * 2);
    if (!all_drawn) return;
    const int all_drawn_cap = RB_MAX_ZONE * 2;
#else
    int all_drawn[RB_MAX_ZONE * 2];
    const int all_drawn_cap = (int)(sizeof(all_drawn) / sizeof(all_drawn[0]));
#endif
    int n_all = 0;
    /* reyell.rs:127-169 — replace mode draws `count` full yells of
       effective_cheer_checks_required(total_blades) cards each; add mode draws
       exactly `count` additional cards. `is_replace` is
       `operation == Add ? false : gs.re_yell_occurred`. */
    int is_replace;
    {
        const char *op = RBE_ANY_STR_2(e, operation, effect_type);
        if (op && !strcmp(op, "add")) is_replace = 0;
        else is_replace = g->re_yell_occurred ? 1 : 0;
    }
    int cards_to_reveal;
    if (is_replace) {
        int tb = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int cid = g->p[pl].stage[s];
            if (cid < 0) continue;
            tb += rb_effective_blade(cid, rb_modmap_val(&g->mods.blade, cid));
        }
        cards_to_reveal = count * (int)rb_effective_cheer_checks_required(
            g, (pl == 0) ? "p1" : "p2", (uint8_t)tb);
    } else {
        cards_to_reveal = count;
    }
    int refreshed[RB_MAX_ZONE];
    int n_refreshed = 0;
    const int from_bottom = g->p[pl].yell_from_bottom;
    for (int k = 0; k < cards_to_reveal; k++) {
        RbPlayer *p = &g->p[pl];
        if (p->deck.n == 0 && p->discard.n > 0)
            r_refresh_deck_collect(g, pl, refreshed, &n_refreshed, RB_MAX_ZONE);
        if (p->deck.n == 0) break;
        int cid;
        if (from_bottom) {
            cid = p->deck.cards[--p->deck.n];
        } else {
            cid = p->deck.cards[0];
            for (int j = 1; j < p->deck.n; j++) p->deck.cards[j - 1] = p->deck.cards[j];
            p->deck.n--;
        }
        rb_revealed_push_owner(g, cid, RB_REVEAL_YELL, pl);
        if (n_all < all_drawn_cap)
            all_drawn[n_all++] = cid;
    }
    /* reyell.rs:194-203 exact-empty boundary: the last re-yell card emptied
       the deck — refresh now while the drawn cards are still in limbo. */
    if (cards_to_reveal > 0 && g->p[pl].deck.n == 0 && g->p[pl].discard.n > 0)
        r_refresh_deck_collect(g, pl, refreshed, &n_refreshed, RB_MAX_ZONE);
    for (int i = 0; i < n_refreshed; i++)
        rb_record_card_movement(g, refreshed[i], RB_CORE_ZONE_WAITROOM, RB_CORE_ZONE_DECK, pl, 0);

    int total_hearts[8];
    memset(total_hearts, 0, sizeof(total_hearts));
    int cheer = 0, draw_total = 0;
    for (int i = 0; i < n_all; i++) {
        int card_blade_hearts[8], note_icons = 0, draw_icons = 0;
        rb_process_yell_revealed_card_icons(g, all_drawn[i], override_color,
                                            total_hearts, &cheer,
                                            card_blade_hearts, &note_icons,
                                            &draw_icons);
        draw_total += draw_icons;
    }
    for (int i = 0; i < draw_total; i++) {
        if (g->p[pl].deck.n == 0 && g->p[pl].discard.n > 0) {
            int before = n_refreshed;
            r_refresh_deck_collect(g, pl, refreshed, &n_refreshed, RB_MAX_ZONE);
            for (int k = before; k < n_refreshed; k++)
                rb_record_card_movement(g, refreshed[k], RB_CORE_ZONE_WAITROOM,
                                        RB_CORE_ZONE_DECK, pl, 0);
        }
        rb_draw(g, pl);
    }

    /* reyell.rs:226-234 — the re-yell reveal snapshot, replace vs append. */
    if (is_replace) g->n_re_yell_revealed_cards = 0;
    for (int i = 0; i < n_all; i++) {
        if (g->n_re_yell_revealed_cards >= RB_MAX_REVEALED_CARDS) break;
        int idx = g->n_re_yell_revealed_cards++;
        g->re_yell_revealed_cards[idx] = all_drawn[i];
        g->re_yell_revealed_owner_plus1[idx] = (unsigned char)(pl + 1);
    }
    /* reyell.rs:303-328 — merge multiple yell abilities in the same 8.3.14
       window into one pending rebuild. */
    {
        int same_owner = g->re_yell_pending && g->re_yell_owner == pl;
        if (same_owner) {
            if (is_replace && !g->re_yell_replace) {
                g->re_yell_replace = 1;
                for (int i = 0; i < 8; i++) g->re_yell_blade_hearts[i] = total_hearts[i];
                g->re_yell_note_icons = cheer;
            } else {
                for (int i = 0; i < 8; i++)
                    g->re_yell_blade_hearts[i] = (int)rb_saturate_u8(
                        (int)g->re_yell_blade_hearts[i] + total_hearts[i]);
                g->re_yell_note_icons = (int)rb_saturate_u8(
                    g->re_yell_note_icons + cheer);
            }
        } else {
            for (int i = 0; i < 8; i++) g->re_yell_blade_hearts[i] = total_hearts[i];
            g->re_yell_note_icons = cheer;
            g->re_yell_owner = pl;
            g->re_yell_replace = is_replace;
        }
    }
    g->re_yell_pending = 1;

    r_log_effect(g, actor, "log_yell_execute", "n=%d", count);
}

/* ==========================================================================
   4. replacement.rs — register / run / apply
   ========================================================================== */

/* replacement.rs:112 register_replacement_effect */
int rb_rules_register_replacement_effect(GameState *g, const AbilityEffect *e)
{
    if (!g || !e) return 0;
    const char *effect_type = rbe_effect_type_str(e);
    if (!effect_type || strcmp(effect_type, "replacement")) return 0;
    const char *original_event = rbe_replaces_event_str(e);
    int is_choice_based = rbe_choice_based_bool(e);
    int card_id = g->activating_card >= 0 ? g->activating_card : -1;
    int player_id = (g->active == 0) ? 0 : 1;
    if (original_event)
        rb_add_replacement_effect(g, card_id, player_id, original_event, e, 1,
                                  is_choice_based);
    return 1;   /* a "replacement" effect_type is always consumed */
}

/* Park the registered body clone; returns its index or -1 when full. */
int rb_rules_park_replacement_body(GameState *g, const AbilityEffect *body)
{
    if (!g || !body) return -1;
    RbRulesState *st = rb_rules_state(g);
    if (!r_reserve((void **)&st->replacement_body, &st->cap_replacement_body,
                   st->n_replacement_body, st->n_replacement_body + 1,
                   sizeof(*st->replacement_body)))
        return -1;
    int idx = st->n_replacement_body;
    st->replacement_body[idx].body = rb_effect_deep_clone(body);
    st->n_replacement_body++;
    return idx;
}

static AbilityEffect *replacement_body_of(GameState *g, int reg_idx)
{
    if (!g || reg_idx < 0 || reg_idx >= g->n_replacement_effects) return NULL;
    RbRulesState *st = rb_rules_state(g);
    /* Bodies are parked one per registration, in registration order. */
    if (reg_idx >= st->n_replacement_body) return NULL;
    return st->replacement_body[reg_idx].body;
}

/* replacement.rs:30 run_replacement_effects
   Returns 1 when the event was replaced, -1 when a choice-based replacement
   pends a prompt (the caller must stop, mirroring Rust's `Err`). */
int rb_rules_run_replacement_effects(GameState *g, int actor, const AbilityEffect *e)
{
    if (!g || !e || !rb_effect_action_str(e)) return 0;
    RbRulesState *st = rb_rules_state(g);
    if (st->resolving_replacement) return 0;
    rb_reset_replacement_effect_flags(g);
    st->resolving_replacement = 1;

    int *idxs = g->n_replacement_effects > 0
        ? (int *)malloc((size_t)g->n_replacement_effects * sizeof(int)) : NULL;
    int *mandatory = g->n_replacement_effects > 0
        ? (int *)malloc((size_t)g->n_replacement_effects * sizeof(int)) : NULL;
    if (g->n_replacement_effects > 0 && (!idxs || !mandatory)) {
        free(idxs); free(mandatory);
        st->resolving_replacement = 0;
        return 0;
    }
    int n_idx = 0;
    for (int i = 0; i < g->n_replacement_effects; i++) {
        RbReplacementEffect *r = &g->replacement_effects[i];
        if (!r->original_event[0]) continue;
        if (strcmp(r->original_event, rb_effect_action_str(e))) continue;
        if (r->applied_this_event) continue;
        idxs[n_idx++] = i;
    }
    if (n_idx == 0) { free(idxs); free(mandatory); st->resolving_replacement = 0; return 0; }

    int n_mand = 0;
    for (int k = 0; k < n_idx; k++) {
        int idx = idxs[k];
        RbReplacementEffect *r = &g->replacement_effects[idx];
        if (r->applied_this_event) continue;
        if (r->is_choice_based) {
            for (int m = 0; m < n_mand; m++) {
                AbilityEffect *b = replacement_body_of(g, mandatory[m]);
                if (b) rb_execute_effect_ex(g, actor, b, g->activating_card);
            }
            st->replacement_index = idx;
            if (st->replacement_source) rb_effect_free(st->replacement_source);
            st->replacement_source = rb_effect_deep_clone(e);
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_CHOICE_VAR(ch_heap);
            if (!ch_heap) return -1;
#define ch (*ch_heap)
#else
            RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
#endif
            ch.kind = RB_CHOICE_SELECT_TARGET;
            ch.actor = actor;
            rb_choice_set_str(&ch.target, "apply_replacement");
            ch.allow_skip = 0;
            char en_desc[192], ja_desc[192];
            snprintf(en_desc, sizeof(en_desc),
                     "Apply replacement effect for action '%s'?", rb_effect_action_str(e));
            snprintf(ja_desc, sizeof(ja_desc),
                     "アクション「%s」の置き換え効果を適用？", rb_effect_action_str(e));
            rb_choice_set_bilingual_descriptions(&ch, en_desc, ja_desc);
            free(idxs); free(mandatory);
            rb_queue_pause_for_choice(g, &ch);
            return -1;   /* pending choice: the caller must stop */
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        r_mark_replacement_applied(g, idx);
        mandatory[n_mand++] = idx;
    }
    for (int m = 0; m < n_mand; m++) {
        AbilityEffect *b = replacement_body_of(g, mandatory[m]);
        if (b) rb_execute_effect_ex(g, actor, b, g->activating_card);
    }
    free(idxs); free(mandatory);
    st->resolving_replacement = 0;
    return 1;
}

/* ==========================================================================
   5. restriction.rs — wait immunity and cannot-live/cannot-activate
   ========================================================================== */

/* restriction.rs:158-174 — record members immune to opponent wait effects.
   The owner is the ability master (queue entry player_id) with activating-card
   owner fallback, resolved via rb_resolve_master_id. */
void rb_rules_record_wait_immune_by_effect(GameState *g, const AbilityEffect *e)
{
    if (!g || !e) return;
    RbRulesState *st = rb_rules_state(g);
    int owner_pl = rb_resolve_master_id(g);
    if (owner_pl < 0 || owner_pl > 1) owner_pl = 0;
    const char *groups_csv = rbe_group_names_str(e);
    const char *ct = e->card_type_field;
    int blade_limit = rbe_blade_limit_has(e) ? rbe_blade_limit_int(e) : 255;
    const char *blade_op = RBE_ANY_STR_2(e, blade_limit_operator, operator);
    int original_blade = rbe_original_value_bool(e);

    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = g->p[owner_pl].stage[s];
        if (cid < 0) continue;
        int base_blade = 0;
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) { base_blade = c.blade; rb_free_card(&c); }
        if (ct && *ct && !rb_card_matches_type(cid, ct)) continue;
        if (!r_group_csv_matches(cid, groups_csv)) continue;
        /* i32: a negative blade modifier is legal here and must not floor. */
        int current_blade = base_blade + rb_mods_get_blade(&g->mods, cid);
        int blade = original_blade ? base_blade : current_blade;
        if (!rb_compare_counts(blade_op, (int)rb_saturate_u8(blade), blade_limit))
            continue;
        r_wait_immune_push(&st->wait_immune, &st->n_wait_immune, &st->cap_wait_immune,
                           cid, owner_pl, 0);
    }
}

/* Rust modifiers.rs:2100-2153 — constant 「…は相手の効果によってはウェイト
   しない」 accumulator, rebuilt every constant pass. */
void rb_rules_constant_wait_immune_clear(GameState *g)
{
    RbRulesState *st = rb_rules_state(g);
    if (st) st->n_constant_wait_immune = 0;
}

void rb_rules_record_constant_wait_immune(GameState *g, const AbilityEffect *e,
                                          int host_cid)
{
    if (!g || !e || host_cid < 0) return;
    RbRulesState *st = rb_rules_state(g);
    int owner_pl = rb_owner_of_card(g, host_cid);
    if (owner_pl < 0 || owner_pl > 1) owner_pl = 0;
    int narrowing =
        rbe_group_names_has(e) ||
        rbe_cost_limit_has(e) ||
        rbe_blade_limit_has(e) ||
        rbe_characters_has(e);
    int protected_ids[RB_STAGE_SIZE];
    int n_protected = 0;
    if (narrowing) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        rb_effect_filter_subset(e, &f);
        int ids[RB_STAGE_SIZE];
        int n_ids = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[owner_pl].stage[s] != RB_EMPTY_SLOT)
                ids[n_ids++] = g->p[owner_pl].stage[s];
        n_protected = rb_matching_ids(&f, ids, n_ids, protected_ids, RB_STAGE_SIZE);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    } else if (host_cid >= 0) {
        protected_ids[n_protected++] = host_cid;
    }
    for (int i = 0; i < n_protected; i++)
        r_wait_immune_push(&st->constant_wait_immune, &st->n_constant_wait_immune,
                           &st->cap_constant_wait_immune, protected_ids[i], owner_pl, 0);
}

/* Q275 「…は相手の効果によってはウェイトしない」 check; `waiter_pl` is the
   player performing the wait effect. */
int rb_rules_is_wait_immune(GameState *g, int member_cid, int waiter_pl)
{
    if (!g || member_cid < 0 || waiter_pl < 0 || waiter_pl > 1) return 0;
    RbRulesState *st = rb_rules_state(g);
    for (int i = 0; i < st->n_wait_immune; i++) {
        if (st->wait_immune[i].member_id != member_cid) continue;
        if (st->wait_immune[i].owner_pl == waiter_pl) continue;
        return 1;
    }
    for (int i = 0; i < st->n_constant_wait_immune; i++) {
        if (st->constant_wait_immune[i].member_id != member_cid) continue;
        if (st->constant_wait_immune[i].owner_pl == waiter_pl) continue;
        return 1;
    }
    return 0;
}

/* restriction.rs:101-105 — 「ライブできない」 per-turn flag. Kept in this
   file's table, so the turn rollover uses a turn stamp instead of a clear. */
void rb_rules_record_cannot_live_by_effect(GameState *g, int actor, const AbilityEffect *e)
{
    if (!g || !e) return;
    RbRulesState *st = rb_rules_state(g);
    int pl = r_player(actor, rb_effect_target_name(e));
    if (pl < 0 || pl > 1) return;
    st->cannot_live_players[pl] = 1;
    st->cannot_live_turn[pl] = g->turn;
}

int rb_rules_cannot_live_player(GameState *g, int pl)
{
    if (!g || pl < 0 || pl > 1) return 0;
    RbRulesState *st = rb_rules_state(g);
    if (st->cannot_live_turn[pl] != g->turn) return 0;
    return st->cannot_live_players[pl];
}

int rb_rules_cannot_activate_player(GameState *g, int pl)
{
    if (!g || pl < 0 || pl > 1) return 0;
    RbRulesState *st = rb_rules_state(g);
    if (st->cannot_activate_turn[pl] != g->turn) return 0;
    return st->cannot_activate_members[pl];
}

/* Per-turn rollover clear: Rust phases.rs:279-281 empties wait_immune_members
   and cannot_activate_members (cannot_live_players is turn-stamped above). */
void rb_rules_clear_turn_state(GameState *g)
{
    if (!g) return;
    RbRulesState *st = rb_rules_state(g);
    st->n_wait_immune = 0;
    st->cannot_activate_members[0] = 0;
    st->cannot_activate_members[1] = 0;
    st->cannot_activate_turn[0] = -1;
    st->cannot_activate_turn[1] = -1;
}

/* Save/restore wait-immunity ledgers across a full GameState reset (trace
   fixture SYNC import). Entries whose member is no longer staged for the
   recorded owner are dropped. */
int rb_rules_wait_immune_save(const GameState *g, int *member_ids, int *owner_pl, int cap)
{
    if (!g || !member_ids || !owner_pl || cap <= 0) return 0;
    RbRulesState *st = rb_rules_state((GameState *)g);
    int n = 0;
    for (int i = 0; i < st->n_wait_immune && n < cap; i++) {
        member_ids[n] = st->wait_immune[i].member_id;
        owner_pl[n] = st->wait_immune[i].owner_pl;
        n++;
    }
    for (int i = 0; i < st->n_constant_wait_immune && n < cap; i++) {
        member_ids[n] = st->constant_wait_immune[i].member_id;
        owner_pl[n] = st->constant_wait_immune[i].owner_pl | 0x100; /* constant half */
        n++;
    }
    return n;
}

void rb_rules_wait_immune_restore(GameState *g, const int *member_ids, const int *owner_pl, int n)
{
    if (!g || !member_ids || !owner_pl || n <= 0) return;
    RbRulesState *st = rb_rules_state(g);
    st->n_wait_immune = 0;
    st->n_constant_wait_immune = 0;
    for (int i = 0; i < n; i++) {
        int cid = member_ids[i];
        int owner = owner_pl[i] & 0xFF;
        int constant = (owner_pl[i] & 0x100) != 0;
        if (owner < 0 || owner > 1 || cid < 0) continue;
        int staged = 0;
        for (int a = 0; a < RB_STAGE_SIZE; a++)
            if (g->p[owner].stage[a] == cid) { staged = 1; break; }
        if (!staged) continue;
        RbRulesWaitImmune **dst = constant ? &st->constant_wait_immune : &st->wait_immune;
        int *cnt = constant ? &st->n_constant_wait_immune : &st->n_wait_immune;
        int *cap = constant ? &st->cap_constant_wait_immune : &st->cap_wait_immune;
        r_wait_immune_push(dst, cnt, cap, cid, owner, 1);
    }
}

/* ==========================================================================
   6. Feeder hooks and accessors
   ========================================================================== */

void rb_rules_note_changed_state_members(GameState *g, const int *cids, int n)
{
    if (!g || !cids || n < 0) return;
    RbRulesState *st = rb_rules_state(g);
    st->n_changed_state_members = 0;
    if (n == 0) return;
    if (!r_reserve((void **)&st->changed_state_members, &st->cap_changed_state_members,
                   0, n, sizeof(*st->changed_state_members)))
        return;
    for (int i = 0; i < n; i++)
        st->changed_state_members[st->n_changed_state_members++] = cids[i];
}

/* Consuming read: restriction application clears the latch after reading it. */
int rb_rules_take_changed_state_members(GameState *g, int *out, int max)
{
    if (!g || !out || max <= 0) return 0;
    RbRulesState *st = rb_rules_state(g);
    int n = st->n_changed_state_members;
    if (n > max) n = max;
    for (int i = 0; i < n; i++) out[i] = st->changed_state_members[i];
    st->n_changed_state_members = 0;
    return n;
}

/* Non-consuming read: the target-selection guard must not clear the latch. */
int rb_rules_peek_changed_state_members(GameState *g, int *out, int max)
{
    if (!g || !out || max <= 0) return 0;
    RbRulesState *st = rb_rules_state(g);
    int n = st->n_changed_state_members;
    if (n > max) n = max;
    for (int i = 0; i < n; i++) out[i] = st->changed_state_members[i];
    return n;
}

void rb_rules_set_conditional_choice(GameState *g, const char *value)
{
    if (!g) return;
    RbRulesState *st = rb_rules_state(g);
    if (st->conditional_choice) { rb_free(st->conditional_choice); st->conditional_choice = NULL; }
    if (!value || !*value) return;
    st->conditional_choice = rb_strdup2(value);
}

const char *rb_rules_get_conditional_choice(GameState *g)
{
    if (!g) return NULL;
    RbRulesState *st = rb_rules_state(g);
    return st->conditional_choice;
}

int rb_rules_consume_choice_repeat(GameState *g)
{
    if (!g) return 0;
    RbRulesState *st = rb_rules_state(g);
    if (st->choice_repeats_remaining > 0) { st->choice_repeats_remaining--; return 1; }
    return 0;
}

void rb_rules_set_choice_repeats(GameState *g, int n)
{
    if (!g) return;
    rb_rules_state(g)->choice_repeats_remaining = n;
}

int rb_rules_apply_pending_replacement(GameState *g, int accept, int actor)
{
    if (!g) return 0;
    RbRulesState *st = rb_rules_state(g);
    if (st->replacement_index < 0) return 0;
    int idx = st->replacement_index;
    st->replacement_index = -1;
    AbilityEffect *original = st->replacement_source;
    st->replacement_source = NULL;
    r_mark_replacement_applied(g, idx);
    if (accept) {
        AbilityEffect *body = replacement_body_of(g, idx);
        if (body) rb_execute_effect_ex(g, actor, body, g->activating_card);
    }
    /* The original is re-executed while resolving_replacement stays set, so
       its own replacement pass is skipped; on accept it is suppressed. */
    if (!accept && original)
        rb_execute_effect_ex(g, actor, original, g->activating_card);
    if (original) rb_effect_free(original);
    st->resolving_replacement = 0;
    return 1;
}
