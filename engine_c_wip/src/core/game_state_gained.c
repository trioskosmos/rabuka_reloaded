#include "rabuka_internal.h"

/* Gained-ability storage and ability-invalidation queries — split out of
 * src/core/game_state_abilities.c (mega-file split, R3). Self-contained: the
 * only static helpers it uses are defined below. */

/* ── Gained-ability storage ─────────────────────────────────────────── */

/* The encoded ability index for a runtime-gained ability is
 * RB_GAINED_ABILITY_INDEX_BASE + gained_idx, ONE constant, shared by every
 * producer and consumer: engine/src/ability/types.rs:384
 *     pub const GAINED_ABILITY_INDEX_BASE: usize = 10_000;
 * and the C spelling of the same value is include/rabuka.h's
 * RB_GAINED_ABILITY_INDEX_BASE. This file used to carry a SECOND, private
 *     #define GAINED_ABILITY_INDEX_BASE 0x8000
 * which nothing else could see, so every pair (card_id, ability_idx) minted
 * here was minted in a different index space from the one src/turn/triggers.c
 * queued into. A 0x8000 index therefore fell into the "printed ability index"
 * arm of every decoder and addressed a nonexistent printed ability, while a
 * 10000 index fell into every `>= GAINED_ABILITY_INDEX_BASE` gained test and
 * was read as gained index 32768 -- past the end of the slot. All three
 * spellings now name rabuka.h's single base. */
/* RB_GAINED_SLOTS / RB_GAINED_PER_SLOT are gone: the store is an owned
   dynamic slot vector, each slot owning a dynamic Ability vector. */

static int find_gained_slot(const GameState *g, uint32_t cid) {
    for (int i = 0; i < g->n_gained_slots; i++)
        if (g->gained_slots[i].card_id == (int)cid) return i;
    return -1;
}

static int alloc_gained_slot(GameState *g, uint32_t cid) {
    int s = find_gained_slot(g, cid);
    if (s >= 0) return s;
    for (int i = 0; i < g->n_gained_slots; i++) {
        if (g->gained_slots[i].card_id == -1) {
            g->gained_slots[i].card_id = (int)cid;
            return i;
        }
    }
    if (g->n_gained_slots >= g->cap_gained_slots) {
        int nc = g->cap_gained_slots > 0 ? g->cap_gained_slots * 2 : 8;
        RbGainedSlot *p = (RbGainedSlot *)realloc(
            g->gained_slots, (size_t)nc * sizeof(*p));
        if (!p) return -1;
        g->gained_slots = p;
        g->cap_gained_slots = nc;
    }
    s = g->n_gained_slots++;
    memset(&g->gained_slots[s], 0, sizeof(g->gained_slots[s]));
    g->gained_slots[s].card_id = (int)cid;
    return s;
}

int rb_card_num_gained_abilities_internal(const GameState *g, uint32_t cid) {
    int s = find_gained_slot(g, cid);
    if (s < 0) return 0;
    return g->gained_slots[s].n;
}

const Ability *rb_card_gained_ability_internal(const GameState *g, uint32_t cid, int idx) {
    int s = find_gained_slot(g, cid);
    if (s < 0) return NULL;
    if (idx < 0 || idx >= g->gained_slots[s].n) return NULL;
    return g->gained_slots[s].abilities[idx];
}

static void retain_retired_gained_ability(GameState *g, Ability *ab) {
    if (!g || !ab) return;
    if (g->n_retired_gained_abilities >= g->cap_retired_gained_abilities) {
        int nc = g->cap_retired_gained_abilities > 0
                     ? g->cap_retired_gained_abilities * 2 : 8;
        Ability **p = (Ability **)realloc(g->retired_gained_abilities,
                                          (size_t)nc * sizeof(*p));
        if (!p) { rb_free_ability(ab); free(ab); return; }
        g->retired_gained_abilities = p;
        g->cap_retired_gained_abilities = nc;
    }
    g->retired_gained_abilities[g->n_retired_gained_abilities++] = ab;
}

static int rb_add_gained_ability(GameState *g, uint32_t cid, const Ability *ab,
                                 int source_id) {
    if (!ab) return -1;
    int s = alloc_gained_slot(g, cid);
    if (s < 0) return -1;
    RbGainedSlot *slot = &g->gained_slots[s];
    int idx = slot->n;
    if (idx >= slot->cap) {
        int nc = slot->cap > 0 ? slot->cap * 2 : 4;
        Ability **p = (Ability **)realloc(slot->abilities, (size_t)nc * sizeof(*p));
        if (!p) return -1;
        int *sp = (int *)realloc(slot->sources, (size_t)nc * sizeof(*sp));
        if (!sp) return -1;
        slot->abilities = p;
        slot->sources = sp;
        slot->cap = nc;
    }
    /* DEEP copy into its own stable heap object; the slot OWNS the result and
       every slot element keeps the same address across vector growth. */
    Ability *dst = (Ability *)calloc(1, sizeof(*dst));
    if (!dst) return -1;
    dst->full_text       = rb_strdup2(ab->full_text);
    dst->triggerless_text = rb_strdup2(ab->triggerless_text);
    dst->triggers        = rb_strdup2(ab->triggers);
    dst->use_limit       = ab->use_limit;
    dst->is_null         = ab->is_null;
    dst->has_keywords    = ab->has_keywords;
    dst->n_keywords      = ab->n_keywords;
    if (ab->n_keywords > RB_MAX_ABILITY_KEYWORDS) dst->n_keywords = RB_MAX_ABILITY_KEYWORDS;
    memcpy(dst->keywords, ab->keywords, sizeof(dst->keywords));
    dst->cost   = ab->cost   ? rb_effect_deep_clone(ab->cost)   : NULL;
    dst->effect = ab->effect ? rb_effect_deep_clone(ab->effect) : NULL;
    slot->abilities[idx] = dst;
    slot->sources[idx] = source_id;
    slot->n = idx + 1;
    return idx;
}

/* Mirror GameState::clear_gained_abilities_for_card
   (engine/src/core/game_state/abilities.rs — the function whose C twin was
   `rb_clear_gained_abilities`, `static` and therefore dead): drop EVERY
   runtime-gained ability registered against `card_id`, freeing each one, and
   release the slot.

   The `static`/unused shape was the bug, not a style nit: the store has three
   independent registration paths (rb_gain_ability, s_gain_ability_from_source,
   s_execute_activate_ability in src/ability/effects/ability.c) and only the
   FIRST records a temp effect, so only it can be unwound by index. The other
   two leave permanent registrations that no expiry pass could ever reach — the
   "granted ability that never expires" class. Rust funnels every one of them
   through clear_gained_abilities_for_card; this is that function, now
   reachable from outside the translation unit so the three duplicated teardown
   loops (ability.c:352, ability.c:472, ability_effects.c:375) and the fourth in
   src/core/modifiers.c:796-805 (rb_on_cards_left_zones) can route through one
   owner. See the CROSS-FILE REQUESTS in the porting report.

   `card_id` is taken as an int (not the internal uint32_t) so the signature
   matches its callers. Returns the number of abilities dropped. */
int rb_clear_gained_abilities_for_card(GameState *g, int card_id) {
    if (!g || card_id < 0) return 0;
    int s = find_gained_slot(g, (uint32_t)card_id);
    if (s < 0) return 0;
    RbGainedSlot *slot = &g->gained_slots[s];
    int dropped = slot->n;
    for (int i = 0; i < slot->n; i++) {
        if (slot->abilities[i]) {
            retain_retired_gained_ability(g, slot->abilities[i]);
            slot->abilities[i] = NULL;
        }
    }
    slot->n = 0;
    slot->card_id = -1;
    return dropped;
}

int rb_register_gained_ability(GameState *g, int card_id, const Ability *ability) {
    return rb_register_gained_ability_from(g, card_id, ability, -1);
}

int rb_register_gained_ability_from(GameState *g, int card_id, const Ability *ability,
                                    int source_id) {
    if (!g || card_id < 0) return -1;
    return rb_add_gained_ability(g, (uint32_t)card_id, ability, source_id);
}

int rb_card_gained_ability_source(const GameState *g, int card_id, int index) {
    if (!g || card_id < 0 || index < 0) return -1;
    int s = find_gained_slot(g, (uint32_t)card_id);
    if (s < 0 || index >= g->gained_slots[s].n) return -1;
    return g->gained_slots[s].sources[index];
}

int rb_remove_gained_ability(GameState *g, int card_id, int index) {
    if (!g || card_id < 0 || index < 0) return 0;
    int s = find_gained_slot(g, (uint32_t)card_id);
    if (s < 0 || index >= g->gained_slots[s].n) return 0;
    RbGainedSlot *slot = &g->gained_slots[s];
    if (slot->abilities[index])
        retain_retired_gained_ability(g, slot->abilities[index]);
    for (int i = index; i + 1 < slot->n; i++) {
        slot->abilities[i] = slot->abilities[i + 1];
        slot->sources[i] = slot->sources[i + 1];
    }
    slot->n--;
    slot->abilities[slot->n] = NULL;
    slot->sources[slot->n] = -1;
    if (slot->n == 0) slot->card_id = -1;
    return 1;
}

void rb_gained_store_free(GameState *g) {
    if (!g) return;
    for (int s = 0; s < g->n_gained_slots; s++) {
        RbGainedSlot *slot = &g->gained_slots[s];
        for (int i = 0; i < slot->n; i++) {
            if (slot->abilities[i]) {
                rb_free_ability(slot->abilities[i]);
                free(slot->abilities[i]);
            }
        }
        if (slot->abilities) free(slot->abilities);
        if (slot->sources) free(slot->sources);
    }
    for (int i = 0; i < g->n_retired_gained_abilities; i++) {
        if (g->retired_gained_abilities[i]) {
            rb_free_ability(g->retired_gained_abilities[i]);
            free(g->retired_gained_abilities[i]);
        }
    }
    free(g->retired_gained_abilities);
    g->retired_gained_abilities = NULL;
    g->n_retired_gained_abilities = 0;
    g->cap_retired_gained_abilities = 0;
    if (g->gained_slots) free(g->gained_slots);
    g->gained_slots = NULL;
    g->n_gained_slots = 0;
    g->cap_gained_slots = 0;
}

int rb_card_num_gained_abilities(const GameState *g, int card_id) {
    if (!g || card_id < 0) return 0;
    return rb_card_num_gained_abilities_internal(g, (uint32_t)card_id);
}

const Ability *rb_card_gained_ability(const GameState *g, int card_id, int index) {
    if (!g || card_id < 0) return NULL;
    return rb_card_gained_ability_internal(g, (uint32_t)card_id, index);
}

/* The ONE gained-aware "what ability does this (card_id, ability_idx) name?"
   entry point. `ability_idx` below RB_GAINED_ABILITY_INDEX_BASE addresses a
   PRINTED ability (rb_decode_card_ability); at or above it, it addresses
   RB_GAINED_ABILITY_INDEX_BASE + gained_idx in the gained store. `out` must be
   a zeroed Ability and the caller owns it (rb_free_ability), so the result can
   be held across a prompt exactly like a decoded one -- which matters, because
   a gained slot is DEEP-copied into the store (see rb_add_gained_ability) and
   mutating the store's copy in place would corrupt every later reader.

   This exists because the two halves of the port disagreed on the index space,
   and the disagreement was invisible at every call site: a caller that reached
   for a gained ability by encoding the index got a silent 0 ("no such
   printed ability") rather than an error. src/ability/ability_queue.c:872 is
   the load-bearing caller and still uses the printed-only decoder; see the
   report. */
/* ability_ops.rs:594-612 (Q342) — once a gained ability has been fired through
   「その【登場】能力をコストを支払わずに発動させる」, clear its automatic triggers
   so the same stored copy cannot fire a second time (e.g. a card printed
   登場/ライブ開始時 must not re-fire at live start). */
void rb_consume_gained_ability_triggers(GameState *g, int card_id, int gidx) {
    if (!g || card_id < 0 || gidx < 0) return;
    int s = find_gained_slot(g, (uint32_t)card_id);
    if (s < 0 || gidx >= g->gained_slots[s].n) return;
    Ability *ab = g->gained_slots[s].abilities[gidx];
    if (ab && ab->triggers) { rb_free(ab->triggers); ab->triggers = NULL; }
}

const Ability *rb_card_ability_ref(const GameState *g, int card_id, int ability_idx) {
    if (!g || card_id < 0) return NULL;
    if (ability_idx >= RB_GAINED_ABILITY_INDEX_BASE) {
        int gidx = ability_idx - RB_GAINED_ABILITY_INDEX_BASE;
        if (gidx < 0) return NULL;
        return rb_card_gained_ability_internal(g, (uint32_t)card_id, gidx);
    }
    return rb_card_ability_get((uint32_t)card_id, ability_idx);
}

static int trigger_text_matches(const char *a, const char *b)
{
    if (!a || !b) return 0;
    if (!strcmp(a, b)) return 1;
    if (rb_trigger_is(a, b) || rb_trigger_is(b, a)) return 1;
    return 0;
}

int rb_card_has_ability_trigger_for(GameState *g, int card_id, const char *trigger)
{
    if (!g || card_id < 0 || !trigger) return 0;
    int count = rb_card_num_abilities((uint32_t)card_id);
    for (int i = 0; i < count; i++) {
        const Ability *ability = rb_card_ability_get((uint32_t)card_id, i);
        if (!ability) continue;
        if (trigger_text_matches(ability->triggers, trigger)) return 1;
    }
    int gained_count = rb_card_num_gained_abilities(g, card_id);
    for (int i = 0; i < gained_count; i++) {
        const Ability *ability = rb_card_gained_ability(g, card_id, i);
        if (ability && trigger_text_matches(ability->triggers, trigger)) return 1;
    }
    return 0;
}

int rb_ability_is_invalidated(const GameState *g, int card_id, const char *trigger)
{
    if (!g || card_id < 0 || !trigger) return 0;
    for (int i = 0; i < g->n_ability_invalidations; i++) {
        const RbAbilityInvalidation *entry = &g->ability_invalidations[i];
        if (entry->card_id == card_id && trigger_text_matches(entry->trigger, trigger))
            return 1;
    }
    return 0;
}

int rb_try_add_ability_invalidation(GameState *g, int card_id, const char *trigger,
                                     const char *duration)
{
    if (!g || card_id < 0 || !trigger) return 0;
    if (rb_ability_is_invalidated(g, card_id, trigger) ||
        !rb_card_has_ability_trigger_for(g, card_id, trigger))
        return 0;
    RbAbilityInvalidation *entry = rb_ability_invalidation_new(g);
    if (!entry) return 0;
    entry->card_id = card_id;
    snprintf(entry->trigger, sizeof(entry->trigger), "%s", trigger);
    snprintf(entry->duration, sizeof(entry->duration), "%s", duration ? duration : "permanent");
    entry->created_turn = g->turn;
    return 1;
}
