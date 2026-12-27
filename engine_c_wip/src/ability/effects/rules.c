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

#include "rabuka.h"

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

#ifdef RB_PROFILE_TIGHT
#define RB_RULES_LIST_CAP   16
#define RB_RULES_MOVED_CAP  12
#else
#define RB_RULES_LIST_CAP   32
#define RB_RULES_MOVED_CAP  16
#endif

typedef struct RbRulesState {
    const GameState *owner;

    /* restriction.rs */
    int cannot_activate_members[2];
    int cannot_live_players[2], cannot_live_turn[2], cannot_activate_turn[2];
    RbRulesWaitImmune wait_immune[RB_RULES_LIST_CAP];
    int n_wait_immune;
    /* constant half of 「相手の効果によってはウェイトしない」, rebuilt per
       constant pass (modifiers.rs) and stored separately like Rust. */
    RbRulesWaitImmune constant_wait_immune[RB_RULES_LIST_CAP];
    int n_constant_wait_immune;

    /* choice.rs / required_hearts.rs */
    int changed_state_members[RB_RULES_MOVED_CAP];
    int n_changed_state_members;
    int moved_cards[RB_RULES_MOVED_CAP];
    int n_moved_cards;
    char conditional_choice[128];
    int has_conditional_choice;
    int choice_repeats_remaining;   /* -1 = None */

    /* replacement.rs */
    int replacement_index;          /* -1 = None */
    AbilityEffect *replacement_source;
    int resolving_replacement;
    RbRulesReplacementBody replacement_body[RB_RULES_LIST_CAP];
    int n_replacement_body;
    struct RbRulesState *next;
} RbRulesState;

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

static int r_extra_bool(const AbilityEffect *e, const char *key, int dflt)
{
    const char *v = rb_effect_extra(e, key);
    if (!v) return dflt;
    return (!strcmp(v, "true") || !strcmp(v, "1"));
}

static const char *r_either(const AbilityEffect *e, const char *a, const char *b)
{
    const char *v = rb_effect_extra(e, a);
    return v ? v : rb_effect_extra(e, b);
}

/* Rust `effect.count_or(default)`. */
static int r_count_or(const AbilityEffect *e, int dflt)
{
    return rb_effect_count_or(e, dflt);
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

/* Rust `self.card_name(gs.activating_card)`. */
static const char *r_activating_name(const GameState *g)
{
    static char buf[64];
    buf[0] = 0;
    if (!g || g->activating_card < 0) return buf;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)g->activating_card, &c)) return buf;
    snprintf(buf, sizeof(buf), "%s", c.name ? c.name : "");
    rb_free_card(&c);
    return buf;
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
    char pp[16];
    r_player_prefix(g, actor, pp, sizeof(pp));
    char msg[256];
    snprintf(msg, sizeof(msg), "%s %s: %s", pp, r_activating_name(g), body);
    rb_log_push_verdict(msg, key, 1);
}

/* Split a comma-separated list; `stride` is the element size. */
static int r_split(const char *s, char *out, int stride, int max)
{
    if (!s || !*s) return 0;
    char buf[512];
    snprintf(buf, sizeof(buf), "%s", s);
    int n = 0;
    char *p = buf;
    while (*p && n < max) {
        char *tok = p;
        while (*p && *p != ',') p++;
        if (*p == ',') { *p = 0; p++; }
        while (*tok == ' ' || *tok == '\t') tok++;
        char *end = tok + strlen(tok);
        while (end > tok && (end[-1] == ' ' || end[-1] == '\t')) end--;
        *end = 0;
        if (!*tok) continue;
        snprintf(out + (size_t)n * stride, stride, "%s", tok);
        n++;
    }
    return n;
}

static void r_mark_replacement_applied(GameState *g, int idx)
{
    if (!g || idx < 0 || idx >= g->n_replacement_effects) return;
    g->replacement_effects[idx].applied_this_event = 1;
}

/* ==========================================================================
   2. choice.rs — per_card_choice_repeats
   ========================================================================== */

/* choice.rs:231 per_card_choice_repeats */
int rb_rules_per_card_choice_repeats(GameState *g, int actor, const AbilityEffect *e)
{
    if (!g || !e) return 0;
    if (!r_extra_bool(e, "per_unit", 0) && !e->per_unit) return 0;
    int pl = r_player(actor, rb_effect_target_name(e));
    const char *zone = r_either(e, "location", "per_unit_type");
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, cf_heap);
    if (!cf_heap) return 0;
#define cf (*cf_heap)
#else
    RbCardFilter cf;
#endif
    rb_effect_filter_subset(e, &cf);
    int qualifying = rb_resolve_per_unit_count(g, pl, zone, cf.card_type,
                                               cf.has_group ? cf.group : NULL,
                                               rb_effect_extra(e, "state"),
                                               g->activating_card);
#ifdef RB_PROFILE_TIGHT
#undef cf
#endif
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
    RbRulesState *st = rb_rules_state(g);
    int count;
    if (r_extra_bool(e, "per_unit", 0) || e->per_unit) {
        /* per_unit with per_unit_source == "previous_moved_cards": sum the costs
           of the cards moved by the preceding action, divide, cap. */
        int total_cost = 0;
        for (int i = 0; i < st->n_moved_cards; i++) {
            if (st->moved_cards[i] < 0) continue;
            Card c;
            if (rb_decode_card_by_index((uint32_t)st->moved_cards[i], &c)) {
                total_cost += c.cost;
                rb_free_card(&c);
            }
        }
        int divisor = e->per_unit_count > 0 ? e->per_unit_count : 1;
        if (divisor < 1) divisor = 1;
        count = total_cost / divisor;
        int cap = rb_effect_repeat_limit_any(e);
        if (cap > 0 && count > cap) count = cap;
    } else if (rb_effect_extra(e, "dynamic_count")) {
        count = rb_effect_count(g, actor, g->activating_card, e, 0);
    } else {
        count = r_count_or(e, 1);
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
        const char *op = r_either(e, "operation", "effect_type");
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
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PERFORM_YELL] actor=%d pl=%d count=%d deck=%d mode=%s reveal=%d\n",
                actor, pl, count, g->p[pl].deck.n, is_replace ? "replace" : "add",
                cards_to_reveal);
    int refreshed[RB_MAX_ZONE];
    int n_refreshed = 0;
    for (int k = 0; k < cards_to_reveal; k++) {
        RbPlayer *p = &g->p[pl];
        if (p->deck.n == 0 && p->discard.n > 0)
            r_refresh_deck_collect(g, pl, refreshed, &n_refreshed, RB_MAX_ZONE);
        if (p->deck.n == 0) break;
        int cid = p->deck.cards[0];
        for (int j = 1; j < p->deck.n; j++) p->deck.cards[j - 1] = p->deck.cards[j];
        p->deck.n--;
        rb_revealed_push_owner(g, cid, RB_REVEAL_YELL, pl);
        if (n_all < all_drawn_cap)
            all_drawn[n_all++] = cid;
    }
    /* reyell.rs:194-203 exact-empty boundary: the last re-yell card emptied
       the deck — refresh now while the drawn cards are still in limbo. */
    if (cards_to_reveal > 0 && g->p[pl].deck.n == 0 && g->p[pl].discard.n > 0)
        r_refresh_deck_collect(g, pl, refreshed, &n_refreshed, RB_MAX_ZONE);
    for (int i = 0; i < n_refreshed; i++)
        rb_record_card_movement(g, refreshed[i], RB_ZONEID_WAITROOM, RB_ZONEID_DECK, pl, 0);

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
                rb_record_card_movement(g, refreshed[k], RB_ZONEID_WAITROOM,
                                        RB_ZONEID_DECK, pl, 0);
        }
        rb_draw(g, pl);
    }

    for (int i = 0; i < 8; i++) g->re_yell_blade_hearts[i] = total_hearts[i];
    g->re_yell_note_icons = cheer;
    g->re_yell_owner = pl;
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
    const char *effect_type = rb_effect_extra(e, "effect_type");
    if (!effect_type || strcmp(effect_type, "replacement")) return 0;
    const char *original_event = rb_effect_extra(e, "replaces_event");
    int is_choice_based = r_extra_bool(e, "choice_based", 0);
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
    if (st->n_replacement_body >= RB_RULES_LIST_CAP) return -1;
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

    int idxs[RB_RULES_LIST_CAP];
    int n_idx = 0;
    for (int i = 0; i < g->n_replacement_effects && n_idx < RB_RULES_LIST_CAP; i++) {
        RbReplacementEffect *r = &g->replacement_effects[i];
        if (!r->original_event[0]) continue;
        if (strcmp(r->original_event, rb_effect_action_str(e))) continue;
        if (r->applied_this_event) continue;
        idxs[n_idx++] = i;
    }
    if (n_idx == 0) { st->resolving_replacement = 0; return 0; }

    int mandatory[RB_RULES_LIST_CAP];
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
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return -1;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch, 0, sizeof(ch));
            ch.kind = RB_CHOICE_SELECT_TARGET;
            snprintf(ch.target, sizeof(ch.target), "apply_replacement");
            ch.allow_skip = 0;
            char en_desc[192], ja_desc[192];
            snprintf(en_desc, sizeof(en_desc),
                     "Apply replacement effect for action '%s'?", rb_effect_action_str(e));
            snprintf(ja_desc, sizeof(ja_desc),
                     "アクション「%s」の置き換え効果を適用？", rb_effect_action_str(e));
            rb_choice_set_bilingual_descriptions(&ch, en_desc, ja_desc);
            rb_queue_pause_for_choice(g, &ch);
            return -1;   /* pending choice: the caller must stop */
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        r_mark_replacement_applied(g, idx);
        if (n_mand < RB_RULES_LIST_CAP) mandatory[n_mand++] = idx;
    }
    for (int m = 0; m < n_mand; m++) {
        AbilityEffect *b = replacement_body_of(g, mandatory[m]);
        if (b) rb_execute_effect_ex(g, actor, b, g->activating_card);
    }
    st->resolving_replacement = 0;
    return 1;
}

/* ==========================================================================
   5. restriction.rs — wait immunity and cannot-live/cannot-activate
   ========================================================================== */

extern int rb_resolve_master_id(const GameState *g);

/* restriction.rs:158-174 — record members immune to opponent wait effects.
   The owner is the ability master (queue entry player_id) with activating-card
   owner fallback, resolved via rb_resolve_master_id. */
void rb_rules_record_wait_immune_by_effect(GameState *g, const AbilityEffect *e)
{
    if (!g || !e) return;
    RbRulesState *st = rb_rules_state(g);
    int owner_pl = rb_resolve_master_id(g);
    if (owner_pl < 0 || owner_pl > 1) owner_pl = 0;
    char groups[8][64];
    int n_groups = r_split(rb_effect_extra(e, "group_names"), &groups[0][0], 64, 8);
    const char *ct = e->card_type_field;
    int blade_limit = rb_effect_extra(e, "blade_limit") ? atoi(rb_effect_extra(e, "blade_limit"))
                                                : 255;
    const char *blade_op = r_either(e, "blade_limit_operator", "operator");
    int original_blade = r_extra_bool(e, "original_value", 0);

    static int wi_dbg = -1;
    if (wi_dbg < 0) wi_dbg = getenv("RB_WAIT_IMMUNE") != NULL;
    if (wi_dbg)
        fprintf(stderr, "[WAIT_IMM] record owner=%d ct='%s' n_groups=%d bl=%d op='%s' orig=%d cur=%d n=%d\n",
                owner_pl, ct ? ct : "-", n_groups, blade_limit,
                blade_op ? blade_op : "-", original_blade,
                g->queue.cur, g->queue.n_entries);

    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = g->p[owner_pl].stage[s];
        if (cid < 0) continue;
        int base_blade = 0;
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) { base_blade = c.blade; rb_free_card(&c); }
        if (ct && *ct && !rb_card_matches_type(cid, ct)) continue;
        if (n_groups > 0) {
            int hit = 0;
            for (int k = 0; k < n_groups; k++)
                if (rb_card_matches_group_str(cid, groups[k])) { hit = 1; break; }
            if (!hit) continue;
        }
        /* i32: a negative blade modifier is legal here and must not floor. */
        int current_blade = base_blade + rb_mods_get_blade(&g->mods, cid);
        int blade = original_blade ? base_blade : current_blade;
        if (wi_dbg)
            fprintf(stderr, "[WAIT_IMM]  slot=%d cid=%d base=%d cur=%d blade=%d pass=%d\n",
                    s, cid, base_blade, current_blade, blade,
                    rb_compare_counts(blade_op, (int)rb_saturate_u8(blade), blade_limit));
        if (!rb_compare_counts(blade_op, (int)rb_saturate_u8(blade), blade_limit))
            continue;
        int dup = 0;
        for (int i = 0; i < st->n_wait_immune; i++)
            if (st->wait_immune[i].member_id == cid) { dup = 1; break; }
        if (!dup && st->n_wait_immune < RB_RULES_LIST_CAP) {
            st->wait_immune[st->n_wait_immune].member_id = cid;
            st->wait_immune[st->n_wait_immune].owner_pl = owner_pl;
            st->n_wait_immune++;
            if (wi_dbg)
                fprintf(stderr, "[WAIT_IMM]  recorded cid=%d owner=%d n=%d\n",
                        cid, owner_pl, st->n_wait_immune);
        }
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
        (rb_effect_extra(e, "group_names") != NULL) ||
        (rb_effect_extra(e, "cost_limit") != NULL) ||
        (rb_effect_extra(e, "blade_limit") != NULL) ||
        (rb_effect_extra(e, "characters") != NULL);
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
    for (int i = 0; i < n_protected && st->n_constant_wait_immune < RB_RULES_LIST_CAP; i++) {
        int dup = 0;
        for (int k = 0; k < st->n_constant_wait_immune; k++)
            if (st->constant_wait_immune[k].member_id == protected_ids[i]) { dup = 1; break; }
        if (dup) continue;
        st->constant_wait_immune[st->n_constant_wait_immune].member_id = protected_ids[i];
        st->constant_wait_immune[st->n_constant_wait_immune].owner_pl = owner_pl;
        st->n_constant_wait_immune++;
    }
    if (getenv("RB_WAIT_IMMUNE"))
        fprintf(stderr, "[WAIT_IMM] constant host=%d owner=%d narrowed=%d protected=%d n=%d\n",
                host_cid, owner_pl, narrowing, n_protected, st->n_constant_wait_immune);
}

/* Q275 「…は相手の効果によってはウェイトしない」 check; `waiter_pl` is the
   player performing the wait effect. */
int rb_rules_is_wait_immune(GameState *g, int member_cid, int waiter_pl)
{
    if (!g || member_cid < 0 || waiter_pl < 0 || waiter_pl > 1) return 0;
    RbRulesState *st = rb_rules_state(g);
    static int wi_dbg = -1;
    if (wi_dbg < 0) wi_dbg = getenv("RB_WAIT_IMMUNE") != NULL;
    if (wi_dbg)
        fprintf(stderr, "[WAIT_IMM] query cid=%d waiter=%d n=%d\n",
                member_cid, waiter_pl, st->n_wait_immune);
    for (int i = 0; i < st->n_wait_immune; i++) {
        if (wi_dbg)
            fprintf(stderr, "[WAIT_IMM]  entry(m=%d owner=%d)\n",
                    st->wait_immune[i].member_id, st->wait_immune[i].owner_pl);
        if (st->wait_immune[i].member_id != member_cid) continue;
        if (st->wait_immune[i].owner_pl == waiter_pl) continue;
        return 1;
    }
    for (int i = 0; i < st->n_constant_wait_immune; i++) {
        if (wi_dbg)
            fprintf(stderr, "[WAIT_IMM]  const_entry(m=%d owner=%d)\n",
                    st->constant_wait_immune[i].member_id,
                    st->constant_wait_immune[i].owner_pl);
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
        RbRulesWaitImmune *dst = constant ? st->constant_wait_immune : st->wait_immune;
        int *cnt = constant ? &st->n_constant_wait_immune : &st->n_wait_immune;
        int dup = 0;
        for (int k = 0; k < *cnt; k++)
            if (dst[k].member_id == cid && dst[k].owner_pl == owner) { dup = 1; break; }
        if (!dup && *cnt < RB_RULES_LIST_CAP) {
            dst[*cnt].member_id = cid;
            dst[*cnt].owner_pl = owner;
            (*cnt)++;
        }
    }
}

/* ==========================================================================
   6. Feeder hooks and accessors
   ========================================================================== */

void rb_rules_note_changed_state_members(GameState *g, const int *cids, int n)
{
    if (!g || !cids) return;
    RbRulesState *st = rb_rules_state(g);
    st->n_changed_state_members = 0;
    for (int i = 0; i < n && i < RB_RULES_MOVED_CAP; i++)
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
    if (!value || !*value) { st->has_conditional_choice = 0; st->conditional_choice[0] = 0; return; }
    snprintf(st->conditional_choice, sizeof(st->conditional_choice), "%s", value);
    st->has_conditional_choice = 1;
}

const char *rb_rules_get_conditional_choice(GameState *g)
{
    if (!g) return NULL;
    RbRulesState *st = rb_rules_state(g);
    return st->has_conditional_choice ? st->conditional_choice : NULL;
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
