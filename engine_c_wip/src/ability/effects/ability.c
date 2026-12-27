#include "rabuka.h"
#include "gen_data.h"   /* RBKA_NUM_ABILITIES_C — the generated ability count */
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

extern const uint32_t RBKA_NUM_ABILITIES;

/* AbilityRef (engine/src/ability/ability_store.rs): a u16 bytecode index over
 * a per-slot OnceLock<Arc<Ability>> cache. Slots decode on first resolve() and
 * live for the process: the compiled-in tables never change, so there is no
 * flush. The caller must not free the returned pointer. */

/* Cache capacity is derived from the generated ability count; out-of-range
 * indices return NULL and are never cached. */
#define RB_ABILITY_CACHE_SLOTS ((int)RBKA_NUM_ABILITIES_C)

/* Per-slot decoded-ability cache; non-NULL is "valid". */
static Ability *g_ability_cache[RB_ABILITY_CACHE_SLOTS];
static int      g_ability_cache_initialized = 0;

_Static_assert(RBKA_NUM_ABILITIES_C > 0,
               "generated ability count is zero — gen_data.h is stale");
_Static_assert(RBKA_NUM_ABILITIES_C <= 0xFFFFu,
               "generated ability count exceeds the u16 range RbAbilityRef.idx can address");

/* ── RbAbilityRef constructors / accessors (ability_store.rs) ─────────── */

RbAbilityRef rb_ability_ref_index(uint16_t idx) {
    RbAbilityRef r;
    r.idx = idx;
    return r;
}

uint16_t rb_ability_ref_idx(const RbAbilityRef *ref) {
    return ref ? ref->idx : 0;
}

/* No peek(): resolve() already returns a borrowed const Ability pointer. */

/* ── Internal helpers ─────────────────────────────────────────────────── */

/* Number of ability indices the cache may hold: generated count (gen_data.h)
   clamped down to the count gen_data.c publishes. */
static uint32_t ability_slot_count(void) {
    uint32_t slots = (uint32_t)RB_ABILITY_CACHE_SLOTS;
    if (RBKA_NUM_ABILITIES < slots) slots = RBKA_NUM_ABILITIES;
    return slots;
}

/* The one range predicate used by resolve(), decode() and cache_size(). */
static int ability_index_in_range(uint16_t idx) {
    return (uint32_t)idx < ability_slot_count();
}

static void ability_cache_ensure_init(void) {
    if (g_ability_cache_initialized) return;
    if (RBKA_NUM_ABILITIES != (uint32_t)RBKA_NUM_ABILITIES_C)
        fprintf(stderr,
                "FATAL: ability-count skew — gen_data.h says %u, "
                "generated/gen_data.c says %u; the ability cache is bounded to "
                "%u slots. These files come from different generator runs: "
                "FIX: bash tools/regen_all.sh\n",
                (unsigned)RBKA_NUM_ABILITIES_C, (unsigned)RBKA_NUM_ABILITIES,
                (unsigned)ability_slot_count());
    g_ability_cache_initialized = 1;
}

/* Decode one ability into a heap-allocated Ability (caller checked range). */
static Ability *ability_decode(uint16_t idx) {
    Ability *a = (Ability *)rb_malloc(sizeof(Ability));
    if (!a) return NULL;
    memset(a, 0, sizeof(*a));
    a->use_limit = -1;
    if (!rb_decode_ability((uint32_t)idx, a)) {
        memset(a, 0, sizeof(*a));
        a->use_limit = -1;
    }
    return a;
}

/* ── Core resolve API ─────────────────────────────────────────────────── */

/* AbilityRef::resolve() -> Arc<Ability>: cached pointer, decoded once.
   NULL for a NULL ref, out-of-range index, or allocation failure. */
const Ability *rb_ability_ref_resolve(const RbAbilityRef *ref) {
    if (!ref) return NULL;

    uint16_t idx = ref->idx;

    ability_cache_ensure_init();
    if (!ability_index_in_range(idx)) return NULL;

    if (g_ability_cache[idx]) return g_ability_cache[idx];

    Ability *decoded = ability_decode(idx);
    if (!decoded) return NULL;

    /* Lost-race is harmless: keep the incumbent and free our duplicate.
       rb_free_ability frees contents only, so free the struct too. */
    if (!g_ability_cache[idx]) {
        g_ability_cache[idx] = decoded;
    } else {
        rb_free_ability(decoded);
        rb_free(decoded);
        decoded = g_ability_cache[idx];
    }
    return decoded;
}

/* AbilityRef::decode(): cache-free, writes an owned Ability into `out`.
   Returns 1 on success; 0 leaves a zeroed default (use_limit = -1). */
int rb_ability_ref_decode(const RbAbilityRef *ref, Ability *out) {
    if (!ref || !out) return 0;
    uint16_t idx = ref->idx;
    ability_cache_ensure_init();
    if (!ability_index_in_range(idx)) {
        memset(out, 0, sizeof(*out));
        out->use_limit = -1;
        return 0;
    }
    memset(out, 0, sizeof(*out));
    out->use_limit = -1;
    return rb_decode_ability((uint32_t)idx, out);
}

/* Legacy alias of resolve(). */
const Ability *rb_ability_ref_to_arc(const RbAbilityRef *ref) {
    return rb_ability_ref_resolve(ref);
}

/* ── Cache management ─────────────────────────────────────────────────── */

/* C-only diagnostic; used by the soak suite. */
int rb_ability_ref_cache_size(void) {
    ability_cache_ensure_init();
    int n = 0;
    for (uint32_t i = 0; i < ability_slot_count(); i++) {
        if (g_ability_cache[i]) n++;
    }
    return n;
}

/* Gain/invalidate ability: engine/src/ability/effects/ability_effects.rs and
   ability_ops.rs. Gained abilities are tracked as temporary score/blade/heart/
   need_heart modifiers with expiry on next recalc (Rule 9.9.1.2). */

static int gain_value(const AbilityEffect *e) {
    const char *value = rb_effect_extra(e, "value");
    if (value) return atoi(value);
    return e && e->count >= 0 ? e->count : 0;
}

static int gain_target(const GameState *g, int actor, const AbilityEffect *e) {
    const char *target_card = rb_effect_extra(e, "target_card");
    if (target_card) return atoi(target_card);
    if (g->n_selected_cards > 0) return g->selected_cards[0];
    const char *target = e ? e->target : NULL;
    int target_actor = actor;
    if (target && (!strcmp(target, "opponent") || !strcmp(target, "other_player")))
        target_actor = actor ^ 1;
    if (!target || !strcmp(target, "self") || !strcmp(target, "activating_card")) {
        if (g->activating_card >= 0) return g->activating_card;
    }
    if (rb_resolver_resume_host(g) >= 0 && target_actor == actor)
        return rb_resolver_resume_host(g);
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        if (g->p[target_actor].stage[i] != RB_EMPTY_SLOT) return g->p[target_actor].stage[i];
    }
    return -1;
}

static int gain_duration(const char *duration) {
    return duration ? rb_parse_duration(duration) : RB_TEMP_PERM;
}

/* ability_ops.rs:211-282 copy_cost_card_ability: copies the printed ability
   selected by ability_gain_trigger from the cost card to this member. */
static void rb_copy_cost_card_ability(GameState *g, int actor, AbilityEffect *e) {
    const char *trigger = rb_effect_extra(e, "ability_gain_trigger");
    if (!trigger || !*trigger) return;
    int source_id = g->n_recently_moved > 0
                        ? g->recently_moved[g->n_recently_moved - 1] : -1;
    if (source_id < 0) return;
    int target = g->activating_card >= 0 ? g->activating_card : -1;
    if (target < 0) {
        target = gain_target(g, actor, e);
    }
    if (target < 0) return;
    int n = rb_card_num_abilities((uint32_t)source_id);
    for (int ai = 0; ai < n; ai++) {
        Ability ab;
        memset(&ab, 0, sizeof(ab));
        if (!rb_decode_card_ability((uint32_t)source_id, ai, &ab)) continue;
        if (rb_ability_matches_trigger(&ab, trigger)) {
            rb_register_gained_ability(g, target, &ab);
            rb_free_ability(&ab);
            return;
        }
        rb_free_ability(&ab);
    }
}

void rb_gain_ability(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;

    /* ability_ops.rs:174-179: parser-stamped copy_ability_from_cost_card. */
    const char *copy_flag = rb_effect_extra(e, "copy_ability_from_cost_card");
    if (!e->gained_effect && copy_flag && !strcmp(copy_flag, "true")) {
        rb_copy_cost_card_ability(g, actor, e);
        return;
    }

    if (e->gained_effect) {
        int target_actor = actor;
        if (e->target && !strcmp(e->target, "opponent")) target_actor = actor ^ 1;
        int target = gain_target(g, target_actor, e);
        if (target < 0) return;
        const char *text = rb_effect_extra(e, "ability_gain");
        if (!text) text = e->text;
        const char *trigger = rb_effect_extra(e, "ability_gain_trigger");
        if (!trigger) trigger = rb_effect_extra(e, "trigger");

        Ability gained;
        memset(&gained, 0, sizeof(gained));
        gained.use_limit = -1;
        gained.full_text = rb_strdup2(text);
        gained.triggerless_text = rb_strdup2(text);
        gained.triggers = rb_strdup2(trigger);
        gained.effect = rb_effect_deep_clone(e->gained_effect);
        int index = rb_register_gained_ability(g, target, &gained);
        if (index < 0) {
            rb_free_ability(&gained);
            return;
        }

        const AbilityEffect *inner = e->gained_effect;
        int is_live_total = inner->target && !strcmp(inner->target, "live_total");
        if (!is_live_total && rb_effect_action_str(inner) && rb_effect_action_type(inner) == RB_ACTION_MODIFY_SCORE) {
            rb_mods_add_score(&g->mods, target, (int16_t)gain_value(inner));
        }

        int dur = gain_duration(rb_effect_extra(e, "duration"));
        if (dur != RB_TEMP_PERM && g->n_temp_effects < RB_MAX_TEMP_EFFECTS) {
            RbTempEffect te;
            memset(&te, 0, sizeof(te));
            te.card_id = target;
            te.dur = dur;
            te.score = is_live_total ? 0 : gain_value(inner);
            te.gained_card_id = target;
            te.gained_index = index;
            g->temp_effects[g->n_temp_effects++] = te;
        }
        if (trigger && rb_trigger_is(trigger, "常時")) rb_recalc_constants(g);
        return;
    }

    int who = actor;
    if (e->target && !strcmp(e->target, "opponent")) who = actor ^ 1;
    RbPlayer *P = &g->p[who];
    int target = -1;
    for (int q = 0; q < RB_STAGE_SIZE; q++) {
        if (P->stage[q] != RB_EMPTY_SLOT) { target = P->stage[q]; break; }
    }
    if (target == -1 && P->hand.n > 0) target = P->hand.cards[0];
    if (target == -1) return;
    /* ability_ops.rs:865-885: no structured gained_effect applies no immediate
       score modifier; only an explicit `value` or the legacy "+N"/"＋N" text
       fallback is a score amount. */
    int score = 0;
    if (rb_effect_extra(e, "value")) score = atoi(rb_effect_extra(e, "value"));
    else if (e->text) {
        const char *plus = strchr(e->text, '+');
        if (!plus) plus = strstr(e->text, "\xef\xbc\x8b"); /* fullwidth ＋ */
        if (plus) {
            plus++;
            int n = 0;
            while (*plus >= '0' && *plus <= '9') { n = n * 10 + (*plus - '0'); plus++; }
            score = n;
        }
    }
    int blade = rb_effect_extra(e, "blade") ? atoi(rb_effect_extra(e, "blade")) : 0;
    int heart = rb_effect_extra(e, "heart") ? atoi(rb_effect_extra(e, "heart")) : 0;
    int need = rb_effect_extra(e, "need_heart") ? atoi(rb_effect_extra(e, "need_heart")) : 0;
    if (score) rb_mods_add_score(&g->mods, target, score);
    if (blade) rb_mods_add_blade(&g->mods, target, blade);
    if (heart) rb_mods_add_heart(&g->mods, target, 0, heart);
    if (need)  rb_mods_add_need_heart(&g->mods, target, 0, need);
    int dur = gain_duration(rb_effect_extra(e, "duration"));
    if (dur != RB_TEMP_PERM && g->n_temp_effects < RB_MAX_TEMP_EFFECTS) {
        RbTempEffect te;
        memset(&te, 0, sizeof(te));
        te.card_id = target;
        te.dur = dur;
        te.score = score;
        te.blade = blade;
        te.heart[0] = heart;
        te.need_heart[0] = need;
        te.gained_card_id = -1;
        te.gained_index = -1;
        g->temp_effects[g->n_temp_effects++] = te;
    }
}

/* src/turn/triggers.c (not declared in rabuka.h). */
void rb_clear_live_scoped_state(GameState *g);

/* Rule 9.2.1.2: expire live-scoped and turn-scoped effects at the live ->
   Active rollover. phases.rs:769 clears live-only state unconditionally
   because some live-scoped writes register no TemporaryEffect. */
void rb_tick_gained(GameState *g){
    if (!g) return;
    if (getenv("RB_LIVE_TRACE")) {
        fprintf(stderr, "[TICK_GAINED] turn=%d phase=%d n_temp=%d\n",
                g->turn, (int)g->phase, g->n_temp_effects);
        for (int i = 0; i < g->n_temp_effects; i++) {
            const RbTempEffect *te = &g->temp_effects[i];
            fprintf(stderr, "[TICK_GAINED] i=%d dur=%d card=%d blade=%d heart=[%d,%d,%d,%d,%d,%d,%d,%d]\n",
                    i, te->dur, te->card_id, te->blade, te->heart[0], te->heart[1],
                    te->heart[2], te->heart[3], te->heart[4], te->heart[5],
                    te->heart[6], te->heart[7]);
        }
    }
    rb_check_expired_effects(g, RB_TEMP_LIVE_END);
    rb_check_expired_effects(g, RB_TEMP_TURN_END);
    /* phases.rs:769 calls clear_live_scoped_state() UNCONDITIONALLY right after
       check_expired_effects() at the live -> Active rollover: some live-scoped
       writes (modify_yell_count, the heart-colour override map) register no
       TemporaryEffect at all, so expiry alone cannot reach them. */
    rb_clear_live_scoped_state(g);
}

/* ability_ops.rs:593-700 execute_gain_ability_from_source for the constant
   scan in turn/triggers.c. Delegates to the shared core and deliberately does
   NOT recalculate constants (the scan runs inside rb_recalc_constants). */
extern int rb_ability_gain_from_source_core(GameState *g, int actor,
                                            AbilityEffect *e, int host_cid);

void rb_gain_ability_from_source(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)rb_ability_gain_from_source_core(g, actor, e, host_cid);
}

/* Rule 9.7.2: a 自動能力 becomes 待機状態 only when its trigger condition is
   met; the prohibition entry makes the trigger scan treat it as not met. */
void rb_suppress_ability_trigger(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    if (!g || !e) return;
    const char *trigger = rb_effect_extra(e, "suppressed_trigger");
    if (!trigger || !*trigger) return;
    char entry[48];
    snprintf(entry, sizeof(entry), "suppress:%d:%s", actor, trigger);
    rb_prohibition_add(g, entry);
}
