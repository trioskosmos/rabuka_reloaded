/* game_state_abilities.c — auto-trigger engine, ability-use tracking, and
    temporary-effect expiry.
    Faithful port of engine/src/core/game_state/abilities.rs.

    Every public function from the Rust file has a working C equivalent.
    Helper functions are added as needed. No stubs, no "not yet implemented". */

#include "rabuka.h"
#include "rb_flat_isa.h"
#include <string.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>

/* ── Helpers ────────────────────────────────────────────────────────── */

/* Mirror abilities.rs::ability_matches_trigger */
int rb_ability_matches_trigger(const Ability *ab, const char *trigger) {
    if (!ab || !trigger) return 0;
    return rb_trigger_is(ab->triggers, trigger);
}

/* Mirror abilities.rs:216-231 (record_ability_use):

        if self.ability_queue.current_entry().is_some_and(|e| e.use_limit_recorded) {
            return false;                              // already recorded this activation
        }
        *self.turn_limited_abilities_used.entry(key).or_insert(0) += 1;   // saturating
        if let Some(e) = self.ability_queue.current_entry_mut() {
            e.use_limit_recorded = true;
        }
        true

   The entry flag is what makes ONE ACTIVATION consume EXACTLY ONE use even
   though the limit is spent from several branch points: the resolver's early
   record (resolver.rs:1180 / :1230), its final record (:1390), the gates
   (gates.rs:160, :308, :318, :331) and the choice resume paths
   (choice.rs:3479, :3663). Without the guard the C spends the limit once per
   CALL SITE instead of once per activation, and the resolver path is the one
   place that fires twice in a single activation — resolve_ability_body reaches
   BOTH its final recording (src/ability/resolver.c:1158-1160) and its
   ability_key recording (:1161-1168) on the same pass, with
   ability_key_cid == host_cid and ability_key_idx == ability_idx, so a
   「{{ターン1回}}」 ability resolved without opening a prompt consumed TWO
   uses and was unrepeatable for the rest of the turn.

   Marking the entry here is also what stops a use being counted twice, by any
   later resolution-time record. The C's old ENQUEUE-time spending
   (rb_record_use + rb_mark_entries_use_limit_recorded, both now deleted) had to
   mark its own entries for exactly this reason. */
void rb_record_ability_use(GameState *g, int cid, int idx) {
    if (!g) return;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[USE_REC_G] g=%p q=%p use_turn=%d n_uses=%d\n", (void *)g,
                (void *)&g->queue, g->queue.use_turn, g->queue.n_uses);
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
        g->queue.entries[g->queue.cur].use_limit_recorded)
        return;
    rb_record_use(&g->queue, cid, idx, g->turn);
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        g->queue.entries[g->queue.cur].use_limit_recorded = 1;
}

/* Mirror abilities.rs::ability_uses_used */
int rb_ability_uses_used(const GameState *g, int cid, int idx) {
    if (!g) return 0;
    return rb_use_count((RbAbilityQueue *)&g->queue, cid, idx, g->turn);
}

/* Mirror abilities.rs::ability_has_remaining_uses */
int rb_ability_has_remaining_uses(const GameState *g, int cid, int idx) {
    if (!g) return 0;
    /* abilities.rs:165-176 reads the use_limit off
       `card_database.get_card(card_id)?.abilities.get(ability_index)`. A
       GAINED index (>= RB_GAINED_ABILITY_INDEX_BASE) does not name a printed
       ability slot, so the lookup misses and Rust's
       `let Some(limit) = limit else { return true }` arm answers TRUE. The C
       range check answered FALSE for every gained index, which is a
       use_limit-independent veto: the trigger-time gate in the TAS scan then
       dropped every runtime-granted 自動/常時 unconditionally, so a gained
       watcher could never fire at all. */
    if (idx >= RB_GAINED_ABILITY_INDEX_BASE) return 1;
    int nab = rb_card_num_abilities((uint32_t)cid);
    if (idx < 0 || idx >= nab) return 1;
    Ability ab;
    if (!rb_decode_card_ability((uint32_t)cid, idx, &ab)) return 1;
    int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
    int used = rb_ability_uses_used(g, cid, idx);
    rb_free_ability(&ab);
    return used < limit;
}

/* Mirror abilities.rs:1070-1078 (`opp_cause_key`).
   ⚠ CORRECTION 2026-10-04 (field census). This used to read only "Mirror
   abilities.rs::opp_cause_key" and the body was NOT a mirror: Rust folds the
   sequence with `(u64::from(seq) << 44).rotate_left(44)`, and this line had the
   bare `s << 44`. For a u16 `seq` a rotate_left(44) of `seq << 44` is exactly
   `seq << 24` (the high bits land at 44+44 = 88 mod 64 = 24, and `seq >> 20` is
   always 0), so the two engines were building their dedupe identities in
   DIFFERENT bit ranges: C in bits 44..59, Rust in bits 24..39. Both are injective
   in `seq`, so no corpus input is expected to separate them — which is precisely
   why it survived — but they do not share a collision set, and the key is compared
   only against keys this same function produced, so a collision in one engine need
   not be a collision in the other.
   ⚠ NOT CHANGED, and the reason is measured, not timidity: making the C faithful
   (s << 24) moves `seq` into bits 24..39, which is exactly where `m << 20` and the
   low half of `num_key` already live, so it makes the identity MORE collision-prone
   and shifts the bit ranges three terms share. That is a parity change to a
   dedupe identity and it wants its own test, not a ride-along in a field-census
   change. BLOCKED-ON: tests/test_parity_foreign_cause.c — a claim for a test that
   pins the identity layout and the once-per-move arm. */
uint64_t rb_opp_cause_key(uint32_t num_key, int moved_card_id, uint16_t seq) {
    uint64_t m = (uint64_t)(uint32_t)moved_card_id;
    uint64_t s = (uint64_t)seq;
    return (uint64_t)num_key ^ (m << 20) ^ (s << 44);
}

/* Mirror abilities.rs:2800 (`GameState::opponent_id`). Rust takes a player_id
   string and returns the other PlayerId; the C folds the two-seat case to the
   seat index, which is the same answer for "p1"/"p2". */
int rb_opponent_id(int pl) { return pl ? 0 : 1; }

/* Defined in src/core/zones.c / src/core/card.c; declared locally because
   include/rabuka.h does not export them (same pattern as
   rb_card_fires_on_opponent_effects below). */
extern int rb_check_effect_position(const char *effect_pos, int card_position);
extern const char *rb_effect_position_any(const AbilityEffect *e);
extern int rb_card_fires_on_opponent_effects(int card_id);

/* abilities.rs:471-479 (and the shared trigger_scan.rs:51-69
   `activation_position_allows`) gates a stage-scan candidate on its printed
   `activation_position` -- 「左サイドエリアに登場した場合のみ発動する」 --
   through zones::check_effect_position. That is a DIFFERENT extra from the
   effect's `position` (the movement/target subject filter that
   rb_effect_position_any reads, card.c:748-750). Reading `position` here
   rejected every watcher whose CONDITION names a position while the card
   stands elsewhere: measured with 冬毬 PL!SP-pb2-011-R -- her 自動 is
   「自分のステージのセンターエリアにいるメンバーがエリアを移動したとき」
   and after her own LS reposition left centre the scan dropped it
   ([QZ_POS_REJECT] pos='center' slot=0), while the Rust twin enqueues it
   (ability_chain_combo_test.rs:162-224). */
static const char *qz_activation_position(const AbilityEffect *e) {
    if (!e) return NULL;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], "activation_position"))
            return e->extra_v[i];
    return NULL;
}

/* Resolve a card_no string to its interned string index. The player-zone
   lookups (`rb_search_player_zones_for_card` / `rb_find_card_by_number_for_player`)
   compare `Card.card_no_idx`, so a textual card number must be interned first.
   Mirrors Rust's `card_no.as_str()` comparisons in abilities.rs:1074. */
static int rb_intern_card_no(const char *card_no) {
    if (!card_no) return -1;
    int tmpl = rb_find_card_by_no(card_no);
    if (tmpl < 0) return -1;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)tmpl, &c)) return -1;
    int idx = (int)c.card_no_idx;
    rb_free_card(&c);
    return idx;
}

/* ── Constant-modifier application ─────────────────────────────────── */

static void apply_constant_node(RbMods *m, int cid, const AbilityEffect *e) {
    if (!e) return;
    int delta = e->count != 0 ? e->count : 1;
    const char *kind = e->source ? e->source : (e->destination ? e->destination : e->action);
    if (!kind) return;
    if (strstr(kind, "score"))            rb_mods_add_score(m, cid, delta);
    else if (strstr(kind, "blade"))       rb_mods_add_blade(m, cid, delta);
    else if (strstr(kind, "heart"))       rb_mods_add_heart(m, cid, 0, delta);
    else if (strstr(kind, "need_heart"))  rb_mods_add_need_heart(m, cid, 0, delta);
    else if (strstr(kind, "cost"))        rb_mods_add_cost(m, cid, delta);
    for (int i = 0; i < e->n_child; i++) apply_constant_node(m, cid, e->child[i]);
}

static int constant_pair_matches(const Ability *ab) {
    if (!ab) return 0;
    return rb_ability_has_trigger(ab, RB_TK_CONSTANT)
        || rb_ability_matches_trigger(ab, "constant")
        || rb_ability_matches_trigger(ab, "continuous")
        || (ab->triggers == NULL || ab->triggers[0] == '\0');
}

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
/* RB_GAINED_SLOTS / RB_GAINED_PER_SLOT are defined in include/rabuka.h: they
   size GameState arrays, not just this file's bookkeeping. */

static int find_gained_slot(const GameState *g, uint32_t cid) {
    for (int i = 0; i < RB_GAINED_SLOTS; i++)
        if (g->gained_card_ids[i] == (int)cid) return i;
    return -1;
}

static int alloc_gained_slot(GameState *g, uint32_t cid) {
    int s = find_gained_slot(g, cid);
    if (s >= 0) return s;
    for (int i = 0; i < RB_GAINED_SLOTS; i++) {
        if (g->gained_card_ids[i] == -1) {
            g->gained_card_ids[i] = (int)cid;
            g->gained_card_n[i] = 0;
            return i;
        }
    }
    return -1;
}

static int rb_card_num_gained_abilities_internal(const GameState *g, uint32_t cid) {
    int s = find_gained_slot(g, cid);
    if (s < 0) return 0;
    return g->gained_card_n[s];
}

static const Ability *rb_card_gained_ability_internal(const GameState *g, uint32_t cid, int idx) {
    int s = find_gained_slot(g, cid);
    if (s < 0) return NULL;
    if (idx < 0 || idx >= g->gained_card_n[s]) return NULL;
    return &g->gained_card_abilities[s][idx];
}

static int rb_add_gained_ability(GameState *g, uint32_t cid, const Ability *ab) {
    if (!ab) return -1;
    int s = alloc_gained_slot(g, cid);
    if (s < 0) return -1;
    int idx = g->gained_card_n[s];
    if (idx >= RB_GAINED_PER_SLOT) return -1;
    /* DEEP copy, and the slot OWNS the result.

       This is the store's ownership contract and it was being violated. Every
       producer treats a successful rb_register_gained_ability as a TRANSFER:
       src/ability/effects/ability.c:284-287 and :448-450 free the source
       struct only on FAILURE, and s_gain_ability_from_source (ability.c:503)
       does `rb_register_gained_ability(...); rb_free_ability(&ability);`
       unconditionally. The consumers agree -- rb_remove_gained_ability and
       rb_clear_gained_abilities below call rb_free_ability on the STORED copy.
       A shallow `= *ab` therefore left the slot pointing at strings and effect
       trees the caller had already freed: the first read of a registered gained
       ability was a use-after-free. It stayed hidden only because nothing ever
       managed to register one (the constant scan never dispatched
       gain_ability_from_source); the moment the scan did, a granted ability
       aborted the process with SIGABRT. */
    Ability *dst = &g->gained_card_abilities[s][idx];
    memset(dst, 0, sizeof(*dst));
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
    g->gained_card_n[s] = idx + 1;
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
    int dropped = g->gained_card_n[s];
    for (int i = 0; i < g->gained_card_n[s]; i++)
        rb_free_ability(&g->gained_card_abilities[s][i]);
    memset(g->gained_card_abilities[s], 0, sizeof(g->gained_card_abilities[s]));
    g->gained_card_n[s] = 0;
    g->gained_card_ids[s] = -1;
    return dropped;
}

/* Mirror the `s if s.starts_with("gain_ability:")` arm of
   GameState::revert_expired_effect (abilities.rs:3127-3152) together with the
   `expired_gain_ability` bookkeeping of check_expired_effects
   (abilities.rs:3211-3249).

   Rust, per expiring gained-ability effect:
     * reverts the immediately-applied per-card score modifier (a live_total
       gain was never applied per card — it lives in the
       p*_constant_total_score_bonus accumulator and dies with the entry), and
     * calls clear_gained_abilities_for_card(card_id) — PER CARD, not per index,
       which is what unwinds the paths that register several abilities at once;
     * sets the `expired_gain_ability` flag, and check_expired_effects finishes
       with `if expired_gain_ability { self.recalculate_constants() }` so the
       cached 常時 total is re-derived AFTER the registration is gone.

   `which` is the C expiry class already used by rb_check_expired_effects:
   0 = everything, RB_TEMP_LIVE_END = live-scoped, RB_TEMP_TURN_END = turn-scoped.
   Returns 1 when a registration was dropped (i.e. constants were re-derived). */
int rb_expire_gained_abilities(GameState *g, int which) {
    if (!g) return 0;
    int changed = 0;
    /* Reverse order, like Rust's `expired_indices.into_iter().rev()`, so an
       index stays valid while earlier entries are removed. */
    for (int i = g->n_temp_effects - 1; i >= 0; i--) {
        const RbTempEffect *te = &g->temp_effects[i];
        if (te->gained_card_id < 0) continue;
        int expire = (which == 0) ||
                     (which == 1 && te->dur == RB_TEMP_LIVE_END) ||
                     (which == 2 && te->dur == RB_TEMP_TURN_END);
        if (!expire) continue;
        /* abilities.rs:3141-3148 — undo the immediate per-card application.
           `score` is the amount the registration applied (ability.c:302 stores
           gain_value(inner), zeroed for a live_total grant), so reverting it is
           symmetric with the apply and is a no-op for live_total grants. */
        if (te->score != 0 && te->card_id >= 0)
            rb_mods_add_score(&g->mods, te->card_id, -te->score);
        if (rb_clear_gained_abilities_for_card(g, te->gained_card_id) > 0)
            changed = 1;
    }
    if (changed) rb_recalc_constants(g);
    return changed;
}

int rb_register_gained_ability(GameState *g, int card_id, const Ability *ability) {
    if (!g || card_id < 0) return -1;
    return rb_add_gained_ability(g, (uint32_t)card_id, ability);
}

int rb_remove_gained_ability(GameState *g, int card_id, int index) {
    if (!g || card_id < 0 || index < 0) return 0;
    int s = find_gained_slot(g, (uint32_t)card_id);
    if (s < 0 || index >= g->gained_card_n[s]) return 0;
    rb_free_ability(&g->gained_card_abilities[s][index]);
    for (int i = index; i + 1 < g->gained_card_n[s]; i++) {
        g->gained_card_abilities[s][i] = g->gained_card_abilities[s][i + 1];
    }
    g->gained_card_n[s]--;
    memset(&g->gained_card_abilities[s][g->gained_card_n[s]], 0, sizeof(Ability));
    if (g->gained_card_n[s] == 0) g->gained_card_ids[s] = -1;
    return 1;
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
    if (s < 0 || gidx >= g->gained_card_n[s]) return;
    Ability *ab = &g->gained_card_abilities[s][gidx];
    if (ab->triggers) { rb_free(ab->triggers); ab->triggers = NULL; }
}

int rb_resolve_card_ability_at(const GameState *g, int card_id, int ability_idx,
                               Ability *out) {
    if (!g || !out || card_id < 0) return 0;
    if (ability_idx >= RB_GAINED_ABILITY_INDEX_BASE) {
        int gidx = ability_idx - RB_GAINED_ABILITY_INDEX_BASE;
        if (gidx < 0 || gidx >= RB_GAINED_PER_SLOT) return 0;
        const Ability *src = rb_card_gained_ability_internal(g, (uint32_t)card_id, gidx);
        if (!src) return 0;
        memset(out, 0, sizeof(*out));
        out->full_text       = rb_strdup2(src->full_text);
        out->triggerless_text = rb_strdup2(src->triggerless_text);
        out->triggers        = rb_strdup2(src->triggers);
        out->use_limit       = src->use_limit;
        out->is_null         = src->is_null;
        out->has_keywords    = src->has_keywords;
        out->n_keywords      = src->n_keywords;
        memcpy(out->keywords, src->keywords, sizeof(out->keywords));
        out->cost   = src->cost   ? rb_effect_deep_clone(src->cost)   : NULL;
        out->effect = src->effect ? rb_effect_deep_clone(src->effect) : NULL;
        return 1;
    }
    return rb_decode_card_ability((uint32_t)card_id, ability_idx, out);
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
        Ability ability;
        if (!rb_decode_card_ability((uint32_t)card_id, i, &ability)) continue;
        int match = trigger_text_matches(ability.triggers, trigger);
        rb_free_ability(&ability);
        if (match) return 1;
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
        !rb_card_has_ability_trigger_for(g, card_id, trigger) ||
        g->n_ability_invalidations >= RB_MAX_ABILITY_INVALIDATIONS)
        return 0;
    RbAbilityInvalidation *entry = &g->ability_invalidations[g->n_ability_invalidations++];
    entry->card_id = card_id;
    snprintf(entry->trigger, sizeof(entry->trigger), "%s", trigger);
    snprintf(entry->duration, sizeof(entry->duration), "%s", duration ? duration : "permanent");
    entry->created_turn = g->turn;
    return 1;
}

/* ── collect_constant_ids_for ──────────────────────────────────────── */

typedef struct { int card_id; int ability_idx; } RbConstantIdPair;

static int rb_collect_constant_ids_for(const GameState *g,
                                       const int *cids, int n,
                                       RbConstantIdPair *out, int max) {
    if (!g || !cids || !out || max <= 0) return 0;
    int count = 0;
    for (int i = 0; i < n; i++) {
        int cid = cids[i];
        if (cid < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            if (!(rb_card_ability_flags((uint32_t)cid, a) & RB_ABFLAG_CONSTANT)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (constant_pair_matches(&ab) && ab.effect) {
                if (count < max) {
                    out[count].card_id = cid;
                    out[count].ability_idx = a;
                    count++;
                }
            }
            rb_free_ability(&ab);
        }
        int ng = rb_card_num_gained_abilities_internal(g, (uint32_t)cid);
        for (int gidx = 0; gidx < ng; gidx++) {
            const Ability *gab = rb_card_gained_ability_internal(g, (uint32_t)cid, gidx);
            if (gab && constant_pair_matches(gab) && gab->effect) {
                if (count < max) {
                    out[count].card_id = cid;
                    out[count].ability_idx = RB_GAINED_ABILITY_INDEX_BASE + gidx;
                    count++;
                }
            }
        }
    }
    return count;
}

int rb_collect_constant_hand_effect_ids(const GameState *g,
                                        RbConstantIdPair *out, int max) {
    if (!g) return 0;
    int ids[RB_MAX_HAND * 2];
    int n = 0;
    for (int i = 0; i < g->p[0].hand.n && n < (int)(sizeof(ids)/sizeof(ids[0])); i++)
        ids[n++] = g->p[0].hand.cards[i];
    for (int i = 0; i < g->p[1].hand.n && n < (int)(sizeof(ids)/sizeof(ids[0])); i++)
        ids[n++] = g->p[1].hand.cards[i];
    return rb_collect_constant_ids_for(g, ids, n, out, max);
}

static int rb_stage_card_ids(const GameState *g, int *out_ids, int max);

int rb_collect_constant_stage_effect_ids(const GameState *g,
                                         RbConstantIdPair *out, int max) {
    if (!g) return 0;
    int ids[RB_STAGE_SIZE * 2];
    int n = rb_stage_card_ids(g, ids, RB_STAGE_SIZE * 2);
    return rb_collect_constant_ids_for(g, ids, n, out, max);
}

/* ── Constant ability resolution ───────────────────────────────────── */

const AbilityEffect *rb_resolve_constant_ability(const GameState *g, int card_id, int ability_idx) {
    if (!g || card_id < 0) return NULL;
    if (ability_idx >= RB_GAINED_ABILITY_INDEX_BASE) {
        int gidx = ability_idx - RB_GAINED_ABILITY_INDEX_BASE;
        const Ability *gab = rb_card_gained_ability_internal(g, (uint32_t)card_id, gidx);
        if (gab && constant_pair_matches(gab)) return gab->effect;
        return NULL;
    }
    int nab = rb_card_num_abilities((uint32_t)card_id);
    if (ability_idx < 0 || ability_idx >= nab) return NULL;
    Ability ab;
    if (!rb_decode_card_ability((uint32_t)card_id, ability_idx, &ab)) return NULL;
    const AbilityEffect *eff = (constant_pair_matches(&ab) && ab.effect) ? ab.effect : NULL;
    rb_free_ability(&ab);
    return eff;
}

/* ── Zone helpers ───────────────────────────────────────────────────── */

static int zone_eq(const char *a, const char *b) {
    if (!a || !b) return 0;
    int a_live = (!strcmp(a, "live") || !strcmp(a, "live_card_zone"));
    int b_live = (!strcmp(b, "live") || !strcmp(b, "live_card_zone"));
    int a_succ = (!strcmp(a, "success") || !strcmp(a, "success_live_zone") ||
                  !strcmp(a, "success_live_card_zone"));
    int b_succ = (!strcmp(b, "success") || !strcmp(b, "success_live_zone") ||
                  !strcmp(b, "success_live_card_zone"));
    if (a_live && b_live) return 1;
    if (a_succ && b_succ) return 1;
    if (a_live && b_succ) return 1;
    if (a_succ && b_live) return 1;
    return !strcmp(a, b);
}

static int prohibition_blocks_zone(const char *p, const char *zone) {
    const char *prefix = "restriction:cannot_place:";
    size_t plen = strlen(prefix);
    if (strncmp(p, prefix, plen) != 0) return 0;
    const char *block = p + plen;
    return zone_eq(block, zone);
}

/* ── Can-place check ────────────────────────────────────────────────── */

int rb_can_place_card_in_zone(const GameState *g, int cid, const char *zone) {
    int nab = rb_card_num_abilities((uint32_t)cid);
    for (int a = 0; a < nab; a++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
        int is_constant = constant_pair_matches(&ab);
        if (zone && strstr(zone, "success"))
            fprintf(stderr, "[CAN_PLACE_DECODE] cid=%d ability=%d constant=%d trigger=%s action=%s dest=%s\n",
                    cid, a, is_constant, ab.triggers ? ab.triggers : "-",
                    ab.effect && ab.effect->action ? ab.effect->action : "-",
                    ab.effect && ab.effect->destination ? ab.effect->destination : "-");
        if (is_constant && ab.effect) {
            const AbilityEffect *e = ab.effect;
            const char *act = e->action ? e->action : "";
            const char *rtype = NULL;
            for (int i = 0; i < e->n_extra; i++)
                if (e->extra_k[i] && !strcmp(e->extra_k[i], "restriction_type"))
                    rtype = e->extra_v[i];
            const char *dest = e->destination;
            for (int i=0;i<e->n_extra && !dest;i++)
                if (e->extra_k[i] && (!strcmp(e->extra_k[i], "destination") ||
                                      !strcmp(e->extra_k[i], "restricted_destination")))
                    dest = e->extra_v[i];
            if (!strcmp(act, "restriction") && rtype && !strcmp(rtype, "cannot_place") &&
                dest && zone_eq(dest, zone)) {
                fprintf(stderr, "[CAN_PLACE] cid=%d zone=%s result=0 reason=cannot_place\n",
                        cid, zone ? zone : "-");
                rb_free_ability(&ab);
                return 0;
            }
        }
        rb_free_ability(&ab);
    }
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[CAN_PLACE_LEDGER] cid=%d zone=%s np=%d npe=%d\n",
                cid, zone ? zone : "-", g->n_prohibition, g->n_prohibition_effects);
        for (int i = 0; i < g->n_prohibition; i++)
            fprintf(stderr, "[CAN_PLACE_LEDGER]   prohibition[%d]='%s'\n", i, g->prohibition[i]);
        for (int i = 0; i < g->n_prohibition_effects; i++)
            fprintf(stderr, "[CAN_PLACE_LEDGER]   effects[%d]='%s'\n", i, g->prohibition_effects[i]);
    }
    for (int i = 0; i < g->n_prohibition; i++)
        if (prohibition_blocks_zone(g->prohibition[i], zone)) return 0;
    for (int i = 0; i < g->n_prohibition_effects; i++)
        if (prohibition_blocks_zone(g->prohibition_effects[i], zone)) return 0;
    return 1;
}

/* ── Movement tracking ──────────────────────────────────────────────── */

void rb_clear_movement_tracking(GameState *g) {
    if (!g) return;
    rb_moved_this_turn_clear(g);
    g->n_cards_appeared_this_turn = 0;
    g->n_recently_moved = 0;
    g->n_recently_appeared = 0;
    g->n_recently_state_changed = 0;
    g->n_batch_movements = 0;
    g->n_position_change_events = 0;
    /* queue.rs:236-243 clears this_batch_triggered_ability_ids in the SAME
       post-loop branch that clears the movement lists above, so the dedupe set
       and the batch it describes always die together. Keeping them here (and
       NOT at the start of every scan) is what stops a post-resolve re-scan of
       the same batch from enqueueing an identical ability twice. */
    if (getenv("RB_MOVE_DEBUG") && g->n_batch_triggered_keys > 0)
        fprintf(stderr, "[BATCH_KEY_CLEAR] movement tracking cleared n=%d\n",
                g->n_batch_triggered_keys);
    g->n_batch_triggered_keys = 0;
}

/* Definitions at :914 / :937 (Rust abilities.rs:248-251 / :1920-1921). */
static void rb_set_just_completed(GameState *g, int key);
static void rb_clear_just_completed(GameState *g);

/* Rust GameState::set_just_completed (abilities.rs:248-251) snapshots the
 * movement batch ALONGSIDE the key, and the re-scan guard's clear is
 * `just_completed_ability_key = None; just_completed_moved.clear();`
 * (abilities.rs:1920-1921). This function is the one C choke point that owns
 * BOTH halves in this file, and it used to write the bare field twice, which is
 * precisely the state the twin exists to remove: a key with no batch, so
 * `just_completed_batch_matches` can never tell a stale re-scan from a fresh
 * event. Routed through the setter/clearer so the snapshot exists. */
void rb_process_with_completed_key(GameState *g, int key) {
    if (!g) return;
    rb_set_just_completed(g, key);
    rb_drain_ability_queue(g);
    rb_clear_just_completed(g);
}

/* ── Condition helpers ──────────────────────────────────────────────── */

/* Integer-valued condition field (wire tag I64), with a fallback for the
   string-encoded numbers some conditions carry. `def` is returned when the
   field is absent. Mirrors Rust's `Condition::get_count() -> Option<u8>`. */
static int rb_cond_get_int(const Condition *c, const char *key, int def) {
    if (!c) return def;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        if (!c->fields[i].key || strcmp(c->fields[i].key, key)) continue;
        if (c->fields[i].v.tag == RB_TAG_I64) return (int)c->fields[i].v.i;
        if (c->fields[i].v.tag == RB_TAG_STR && c->fields[i].v.s)
            return atoi(c->fields[i].v.s);
    }
    return def;
}

/* Boolean-valued condition field (wire tag TRUE, or the string "true").
   Mirrors Rust's `Condition::get_self_target() -> Option<bool>`, which the
   TAS movement gate (abilities.rs:614) and §9.7.2.1 (abilities.rs:941) read. */
static int rb_cond_get_bool(const Condition *c, const char *key, int def) {
    if (!c) return def;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        if (!c->fields[i].key || strcmp(c->fields[i].key, key)) continue;
        const CondValue *v = &c->fields[i].v;
        if (v->tag == RB_TAG_TRUE) return 1;
        if (v->tag == RB_TAG_FALSE) return 0;
        if (v->tag == RB_TAG_I64) return v->i != 0;
        if (v->tag == RB_TAG_STR && v->s)
            return !strcmp(v->s, "true") || !strcmp(v->s, "yes") || !strcmp(v->s, "1");
    }
    return def;
}

static int rb_condition_tree_has_text(const Condition *c, const char *needle) {
    if (!c || !needle) return 0;
    const char *t = rb_cond_get_str(c, "text");
    if (t && strstr(t, needle)) return 1;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondValue *dv = &c->fields[i].v;
        if (dv->tag == RB_TAG_OBJVAR && dv->cond && rb_condition_tree_has_text(dv->cond, needle))
            return 1;
        if (dv->tag == RB_TAG_ARRAY)
            for (uint32_t j = 0; j < dv->arr_n; j++)
                if (dv->arr[j].tag == RB_TAG_OBJVAR && dv->arr[j].cond
                    && rb_condition_tree_has_text(dv->arr[j].cond, needle))
                    return 1;
    }
    return 0;
}

static int rb_condition_is_event_based(const Condition *c) {
    if (!c) return 0;
    switch (c->variant) {
        case RB_COND_MOVEMENT: return 1;
        case RB_COND_STATE:    return 1;
        case RB_COND_LOCATION: {
            const char *loc = rb_cond_get_str(c, "location");
            return !(loc && !strcmp(loc, "revealed_cards"));
        }
        case RB_COND_COMPOUND:
            /* Rust recurses through `Condition::get_conditions()`, which yields
               the children of a compound / or_condition regardless of whether
               the wire nests them as direct fields or inside a `conditions`
               array. Both shapes must be walked or a compound whose only
               event-based child sits in the array escapes the pre-filter. */
            for (uint32_t i = 0; i < c->n_fields; i++) {
                const CondValue *dv = &c->fields[i].v;
                if (dv->tag == RB_TAG_OBJVAR && dv->cond &&
                    rb_condition_is_event_based(dv->cond)) return 1;
                if (dv->tag == RB_TAG_ARRAY)
                    for (uint32_t j = 0; j < dv->arr_n; j++)
                        if (dv->arr[j].tag == RB_TAG_OBJVAR && dv->arr[j].cond &&
                            rb_condition_is_event_based(dv->arr[j].cond)) return 1;
            }
            return 0;
        default: return 0;
    }
}

static int rb_queue_key(int cid, int a);
static void rb_build_ability_queue_entry(GameState *g, int card_id, int ability_idx,
                                         const char *card_no, const char *player_id,
                                         const char *trigger_type,
                                         const int *trigger_moved_cards, int n_moved,
                                         int triggering_member_id);
static int rb_effect_is_ability_resolution_watcher(const AbilityEffect *e);
/* Defined with the opponent-cause watcher hook below (Rust
   abilities.rs:506-545); the stage TAS scan needs it earlier.
   NOT static: pinned directly by tests/test_parity_foreign_cause.c, because the
   fix that moved this scan from g->batch_movements to g->turn_area_movements
   moved ZERO failures across 33 suites — i.e. no corpus ability exercises the
   arm — so without a test of its own the next agent would have no reason to
   keep the corrected vector and would revert it. include/rabuka.h is owned
   elsewhere, so the test carries its own extern. */
int rb_hooked_by_foreign_cause(const GameState *g, const AbilityEffect *e,
                               int card_id, int player);
static void rb_set_just_completed(GameState *g, int key);
static int rb_just_completed_batch_matches(const GameState *g,
                                            const int *moved, int n_moved);

/* ability_queue.c:714-722, called from rb_emit_auto_ability_choice below.
 * include/rabuka.h carries `rb_queue_pause_for_choice` (rabuka.h:3050) but NOT
 * this sibling, so the call at :4270 compiled only while some other
 * translation unit leaked a declaration into the build. Declared here, in the
 * one file that calls it, rather than by editing rabuka.h — same idiom as
 * rb_queue_key / rb_build_ability_queue_entry above. */
void rb_queue_pause_for_auto_ability_choice(GameState *g, const RbChoice *choice);

/* Number of entries in the condition's `locations` filter, or -1 when the field
   is absent. Mirrors Rust's `Option<&[String]> cond.get_locations()`: the TAS
   movement gate needs to tell "no location filter" (len < 2 holds vacuously)
   from "two locations" (the gate must NOT fire). Collapsing the two — which is
   what the previous movement gate did by never looking at `locations` at all —
   is what suppressed every 「このメンバーがX/Yに移動したとき」-shaped watcher
   whose card was not in the current batch. */
static int rb_cond_locations_count(const Condition *c) {
    if (!c) return -1;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, "locations")) continue;
        if (f->v.tag == RB_TAG_ARRAY) {
            int n = 0;
            for (uint32_t j = 0; j < f->v.arr_n; j++)
                if (f->v.arr[j].tag == RB_TAG_STR && f->v.arr[j].s && f->v.arr[j].s[0])
                    n++;
            if (n > 0) return n;
        }
        if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0]) return 1;
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond) {
            int n = rb_cond_locations_count(f->v.cond);
            if (n > 0) return n;
        }
    }
    return -1;
}

/* `condition.get_trigger_event().and_then(|t| t.location)` — the nested
   location Rust falls back to in is_stale_discard_condition
   (abilities.rs:492-497). A trigger_event arrives on the wire as a nested
   condition object under the "trigger_event" key. */
static const char *rb_cond_trigger_event_location(const Condition *c) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, "trigger_event")) continue;
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond) {
            const char *loc = rb_cond_get_str(f->v.cond, "location");
            if (loc && loc[0]) return loc;
        }
        if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0]) return f->v.s;
    }
    return NULL;
}

/* Mirror GameState::is_stale_discard_condition (abilities.rs:486-501).
   Return 1 when the condition can never be satisfied by a card that is not in
   the discard, so the TAS scan must not queue it.

        if condition.get_source() == Some("preceding_moved") || card_is_in_discard {
            return false;
        }
        let location = condition.get_location()
            .or_else(|| condition.get_trigger_event().and_then(|t| t.location.as_deref()))
            .unwrap_or("");
        Zone::from_str(location) == Some(Zone::Discard)
            && (condition.get_card_type().as_deref() == Some("member_card")
                || condition.get_target() == Some("self"))

   Two arms were missing from the C copy and both change which abilities get
   gathered:

   * the `source == "preceding_moved"` EXEMPTION. A 「〜が控え室に入ったとき」
     watcher with `source: preceding_moved` watches OTHER cards reaching the
     discard; the card carrying it is on stage by construction, so the stale-
     discard test fired and the TAS dropped it — permanently, from every scan.
     This is the whole discard_watch watcher family.
   * the `get_trigger_event().location` fallback, for the conditions that carry
     the zone there rather than on a `location` key.

   The parenthesisation of the final conjunction is Rust's and is reproduced
   literally: `zone_is_discard && (card_type == member_card || target ==
   "self")`. (The previous C spelling happened to bind the same way, but it was
   an unparenthesised `&&`/`||` mix inside an enclosing `&&` — exactly the
   shape that silently changes meaning the next time an arm is added.) */
static int rb_is_stale_discard_condition(const Condition *c, int card_is_in_discard) {
    if (!c) return 0;
    const char *src = rb_cond_get_str(c, "source");
    if ((src && !strcmp(src, "preceding_moved")) || card_is_in_discard) return 0;
    const char *loc = rb_cond_get_str(c, "location");
    if (!loc || !loc[0]) loc = rb_cond_trigger_event_location(c);
    if (!loc || strcmp(loc, "discard")) return 0;
    const char *ct = rb_cond_get_str(c, "card_type");
    const char *tgt = rb_cond_get_str(c, "target");
    return ((ct && !strcmp(ct, "member_card")) || (tgt && !strcmp(tgt, "self"))) ? 1 : 0;
}

/* ══ DEAD TWINS — NOT COVERAGE. Do not read these as landed work. ═════════════
 *
 * gcc reports six unused static functions and one unused local in this file
 * (`make warnings-audit`; identical set at the pre-wave baseline, so none of it
 * is new). They are NOT harmless leftovers and NOT duplicates of the live code.
 * Measured against the live paths in this same file:
 *
 *   rb_claim_batch_slot (abilities.rs:510-524)
 *       the dedup body is INLINED and DUPLICATED at FOUR enqueue sites instead
 *       of being routed through the twin: :989-1000 (the push helper), :2021-
 *       2029 and :2095-2102 (the two ability scans) and :2291-2298 (the batch
 *       scan). Every site re-implements only the `batch_triggered_keys` half.
 *
 *   rb_set_just_completed (:183-186) / rb_just_completed_batch_matches
 *   (:195-200) / rb_clear_just_completed
 *       NEVER CALLED, so the live sites at :985, :2021 and :2095 still veto with
 *       a bare `key == g->just_completed_ability_key`, which is exactly the bug
 *       this twin's own comment above says was fixed ("the C kept only the key,
 *       so `key == just_completed_ability_key` vetoed unconditionally and every
 *       second event of a turn was swallowed"). The fresh-batch rule is
 *       therefore still ABSENT from the running engine.
 *
 *   rb_requires_this_move (abilities.rs:570-575)
 *       never called; the stage/live/moved scans at :2021/:2095/:2291 do not
 *       apply the 「placed and this card is not among the moves」 exclusion.
 *
 *   rb_is_stale_discard_condition (see its own comment above for what it
 *       protects) — never called.
 *
 * ⛔ WHY THEY ARE NOT WIRED HERE, and why they cannot be:
 *   IMPOSSIBLE from this file alone. `rb_set_just_completed` is static, so the
 *   two LIVE writers of `g->just_completed_ability_key` — src/ability/
 *   ability_queue.c:1535 and :1571 — cannot call it. The twin was written on
 *   the explicit assumption that the `key` field in the side-table record
 *   detects "a key this file never recorded" and falls back to the legacy
 *   veto. So even wiring the reader here would leave `rb_just_completed_
 *   batch_matches` returning 1 on every call: the snapshot is untrusted by
 *   construction. Wiring requires the setter to be callable across translation
 *   units, which means either making it non-static (a rabuka.h prototype) or
 *   moving `just_completed_moved` into the GameState struct — and
 *   include/rabuka.h is not this task's file.
 *     BLOCKED-ON: include/rabuka.h — `void rb_set_just_completed(GameState *g, int key);`
 *       beside the queue prototypes (~rabuka.h:1890-1900), and the three call
 *       sites in src/ability/ability_queue.c:1535 / :1571 routed through it;
 *       or add `int just_completed_moved[RB_MAX_RECENTLY_MOVED];
 *       int just_completed_moved_n;` to GameState so the snapshot needs no
 *       side table and no cross-TU setter.
 *     BLOCKED-ON: src/ability/ability_queue.c:1535 / :1571 — route the two
 *       live `just_completed_ability_key` writers through the setter.
 *   Until both land, the four enqueue sites above keep the older inline form and
 *   the twin functions keep their Rust citations as a specification of what the
 *   running engine still lacks.
 */

/* Mirror GameState::requires_this_move (abilities.rs:570-575):

        cond.get_self_target().unwrap_or(false)
            && cond.get_movement() == Some("moved")
            && cond.get_locations().is_none_or(|l| l.len() < 2)
            && !moved_cards.contains(&card_id)

   i.e. true means "a 「置かれた」 trigger, and this card is NOT among this
   event's moves" — the caller then skips the ability. */
static int rb_requires_this_move(const Condition *c, int card_id,
                                 const int *moved_cards, int n_moved) {
    if (!c) return 0;
    if (!rb_cond_get_bool(c, "self_target", 0)) return 0;
    const char *mov = rb_cond_get_str(c, "movement");
    if (!mov || strcmp(mov, "moved")) return 0;
    int nloc = rb_cond_locations_count(c);
    if (nloc >= 2) return 0;
    for (int i = 0; i < n_moved; i++)
        if (moved_cards && moved_cards[i] == card_id) return 0;
    return 1;
}

/* Mirror GameState::just_completed_batch_matches (abilities.rs:195-200) plus
   GameState::set_just_completed (:183-186).

   Rust snapshots the movement batch ALONGSIDE the just-completed key, and the
   re-scan guard only vetoes the just-completed ability when the scan shows the
   SAME batch (a stale re-scan) or when either side is empty. A scan with a
   DIFFERENT non-empty batch is a fresh event and MAY re-fire the ability — that
   is the turn-2+ budget case (`rurino_use_limit_blocks_second_same_turn`:
   「the second qualifying event in the same turn grants again」).

   The C kept only the key, so `key == just_completed_ability_key` vetoed
   unconditionally and every second event of a turn was swallowed.

   The batch snapshot lives in a per-(game, key) side table because
   include/rabuka.h — which carries `just_completed_ability_key` — is owned by
   another agent. The `key` field on the record is what makes this safe against
   the two writers of `just_completed_ability_key` that bypass this setter
   (src/ability/ability_queue.c:957 and :993): a key this file never recorded
   leaves the snapshot untrusted and the predicate falls back to Rust's
   legacy-caution arm (true = veto), which is the pre-existing behaviour. */
#ifdef RB_PROFILE_TIGHT
#define RB_JUST_COMPLETED_SLOTS 2
#else
#define RB_JUST_COMPLETED_SLOTS 8
#endif
typedef struct {
    const GameState *g;
    int turn;
    int key;
    int n;
    int moved[RB_MAX_RECENTLY_MOVED];
} RbJustCompletedBatch;
static RbJustCompletedBatch s_just_completed[RB_JUST_COMPLETED_SLOTS];
static int s_n_just_completed;

static void rb_set_just_completed(GameState *g, int key) {
    if (!g) return;
    g->just_completed_ability_key = key;
    if (key < 0) return;
    int slot = -1, dead = -1;
    for (int i = 0; i < s_n_just_completed; i++) {
        if (s_just_completed[i].g == g && s_just_completed[i].key == key) { slot = i; break; }
        if (slot < 0 && dead < 0 && s_just_completed[i].g != g) dead = i;
    }
    if (slot < 0) {
        if (s_n_just_completed < RB_JUST_COMPLETED_SLOTS) slot = s_n_just_completed++;
        else slot = (dead >= 0) ? dead : 0;
    }
    s_just_completed[slot].g = g;
    s_just_completed[slot].turn = g->turn;
    s_just_completed[slot].key = key;
    int n = g->n_recently_moved;
    if (n < 0) n = 0;
    if (n > RB_MAX_RECENTLY_MOVED) n = RB_MAX_RECENTLY_MOVED;
    for (int i = 0; i < n; i++) s_just_completed[slot].moved[i] = g->recently_moved[i];
    s_just_completed[slot].n = n;
}

static void rb_clear_just_completed(GameState *g) {
    if (!g) return;
    g->just_completed_ability_key = -1;
    for (int i = 0; i < s_n_just_completed; i++)
        if (s_just_completed[i].g == g) { s_just_completed[i].g = NULL; s_just_completed[i].n = 0; }
}

static int rb_just_completed_batch_matches(const GameState *g,
                                           const int *moved, int n_moved) {
    if (!g) return 1;
    int key = g->just_completed_ability_key;
    if (key < 0) return 1;
    int snap_n = 0;
    const int *snap = NULL;
    for (int i = 0; i < s_n_just_completed; i++)
        if (s_just_completed[i].g == g && s_just_completed[i].key == key &&
            s_just_completed[i].turn == g->turn) {
            snap = s_just_completed[i].moved;
            snap_n = s_just_completed[i].n;
            break;
        }
    /* `turn` is in the trust test on purpose. Rust keeps `just_completed_moved`
       INSIDE GameState (mod.rs:338), so a snapshot physically cannot outlive
       the state it was taken from; this file keeps it in a file-static table
       that survives every test case, so a later GameState landing on a
       recycled address with the same key would otherwise read a batch that
       belongs to a different game. Mismatched turn -> untrusted -> the legacy
       veto, i.e. the conservative direction. */
    if (!snap) return 1;               /* untrusted snapshot -> legacy caution */
    if (snap_n == 0 || n_moved == 0) return 1;
    if (snap_n != n_moved) return 0;
    for (int i = 0; i < snap_n; i++)
        if (snap[i] != moved[i]) return 0;
    return 1;
}

/* ── batch_triggered_keys: the one dedupe set, five call sites ─────────────
 *
 * Rust core/game_state/mod.rs:343 declares
 *
 *     pub this_batch_triggered_ability_ids: SmallVec<[u32; 16]>,
 *
 * a HEAP-backed SmallVec: the `16` is the inline capacity, not a ceiling, so
 * `claim_batch_slot` (abilities.rs:576-590) can `triggered.push(num_key)` an
 * unbounded number of times and NEVER drops a trigger.
 *
 * The C's counterpart is `int batch_triggered_keys[64]` (rabuka.h:1866), a fixed
 * array with no overflow path at all. The pre-port body of rb_claim_batch_slot
 * therefore made the capacity check part of the ADMISSION decision:
 *
 *     if (g->n_batch_triggered_keys >= cap) return 0;   // DO NOT ENQUEUE
 *
 * so a 65th distinct trigger in one movement batch was silently discarded —
 * the opposite of Rust, and invisible because nothing printed. That single
 * line is fixed here by making the two decisions SEPARATE, the way Rust's are:
 * the dedupe set answers "has this key already fired in THIS batch?", and the
 * capacity answers only "can the dedupe set remember it?". A key that cannot be
 * remembered is not a reason to drop a trigger; it is a reason to say so.
 *
 * The cap itself is unchanged on purpose: `batch_triggered_keys` sits in the
 * MIDDLE of GameState, sizeof(GameState) is pinned at RB_GAMESTATE_BYTES_PINNED
 * (tests/test_harness_self.c) and Makefile:3, and a field may only be APPENDED.
 * Growing the array is therefore a rabuka.h + harness_self change, not this
 * file's; what this file owns is the behaviour and the loudness.
 */
static int rb_batch_key_seen(const GameState *g, int key) {
    if (!g) return 0;
    for (int i = 0; i < g->n_batch_triggered_keys; i++)
        if (g->batch_triggered_keys[i] == key) return 1;
    return 0;
}

/* Record `key` as triggered in this batch. Returns 1 when it was stored and 0
 * when the fixed array is full — and in the 0 case it says so on stderr, which
 * the old inline `if (n < cap) keys[n++] = key;` never did. */
static int rb_batch_key_record(GameState *g, int key) {
    if (!g) return 0;
    int cap = (int)(sizeof(g->batch_triggered_keys) /
                    sizeof(g->batch_triggered_keys[0]));
    if (g->n_batch_triggered_keys >= cap) {
        fprintf(stderr,
                "[BATCH_KEY_OVERFLOW] cap=%d key=%d (card=%d ab=%d) NOT RECORDED "
                "-- Rust this_batch_triggered_ability_ids is a SmallVec and keeps "
                "it, so the trigger still fires; only the within-batch dedupe is "
                "lost. A silent drop here is a parity defect, not a capacity.\n",
                cap, key, key >> 16, key & 0xFFFF);
        return 0;
    }
    g->batch_triggered_keys[g->n_batch_triggered_keys++] = key;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[BATCH_KEY_RECORD] key=%d card=%d ab=%d n=%d\n",
                key, key >> 16, key & 0xFFFF, g->n_batch_triggered_keys);
    return 1;
}

/* Mirror GameState::claim_batch_slot (abilities.rs:569-590). Two guards that
 * the stage scan, the live-card scan and the moved-card scan all share, and
 * which must not drift: the just-completed ability re-fires only on a FRESH
 * batch, and nothing already claimed in THIS batch may re-enqueue. Returns 1
 * when the caller may enqueue.
 *
 * NOTE the capacity is NOT an admission gate here any more: an unremembered key
 * still enqueues (Rust pushes unconditionally). Only an already-seen key or the
 * just-completed same-batch veto refuses. */
static int rb_claim_batch_slot(GameState *g, int num_key, int skip_key,
                               int same_batch_as_completed) {
    if (skip_key == num_key && same_batch_as_completed) return 0;
    if (rb_batch_key_seen(g, num_key)) return 0;
    rb_batch_key_record(g, num_key);
    return 1;
}

/* ── Enqueue-time use-limit consumption: GONE ────────────────────────────
   HISTORICAL. The C port used to consume a turn-limited ability's use at
   ENQUEUE — `rb_record_use` right after each enqueue, immediately followed by
   `rb_mark_entries_use_limit_recorded` over the entries just added. Rust never
   does that: enqueue_printed_ability (abilities.rs:1282-1326) constructs the
   entry with use_limit_recorded: false (abilities.rs:270) and records nothing,
   and the only writer of turn_limited_abilities_used is record_ability_use
   (abilities.rs:216-231), reached from resolution.

   The interim shape existed only because the resolution-time gate in
   pca_resolve_entry is `if (ab->use_limit > 0 && !entry->use_limit_recorded)`:
   an entry that had already paid for itself would otherwise be rejected by its
   own use. Marking the entry closed that loop, but it also meant the gate could
   never fire for it, so a second activation of a 「{{ターン1回}}」 in the same
   turn was admitted. And the pair could only ever be removed TOGETHER: drop the
   flag and keep the record and the entry is admitted whether or not its use was
   spent, while every resolution record early-returns on a set flag and the use
   is never spent at all.

   The blocker was that pca_resolve_entry had no Early record, so the only two it
   had sat at the declined-optional-cost arm and AFTER rb_execute_effect_ex —
   for the whole duration of the effect the ability still looked unused, the
   post-resolution re-scan re-enqueued it, and it fired twice. With
   UseLimitPhase::Early in place (gates.rs:301-310, at resolver.rs:1353's
   position, BEFORE the effect) each pair could be deleted one site at a time,
   which is what has now happened to all five:
     1. rb_queue_yell_ability
     2. queue_zone_abilities
     3. queue_moved_cards_abilities
     4. the opponent-cause watchers
     5. rb_trigger_each_time_for_member
   src/turn/triggers.c and src/ability/effects/ability.c were already clear.
   `rb_mark_entries_use_limit_recorded` had no callers left and is deleted with
   this comment; the helper that replaced it is
   `drain_record_ability_use` in src/ability/ability_queue.c, which publishes
   g->queue.cur around the one call so the entry-scoped guard points at the
   entry actually being resolved. */

static int rb_condition_requires_yell(const Condition *c) {
    if (!c) return 0;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->key && !strcmp(f->key, "yell_trigger") &&
            f->v.tag == RB_TAG_TRUE) return 1;
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond &&
            rb_condition_requires_yell(f->v.cond)) return 1;
        if (f->v.tag == RB_TAG_ARRAY) {
            for (uint32_t j = 0; j < f->v.arr_n; j++)
                if (f->v.arr[j].tag == RB_TAG_OBJVAR && f->v.arr[j].cond &&
                    rb_condition_requires_yell(f->v.arr[j].cond)) return 1;
        }
    }
    return 0;
}

/* Is this condition (recursively) a clause over the reveal pool? Rust's
   event dispatch never pre-filters a Location condition whose location is
   revealed_cards (event_bus.rs:443-473 needs_dispatch_prefilter): the clause
   is evaluated when the queued ability RESOLVES, not when it is scanned, so
   an ability like DIA's 「公開されたカードの中にライブカードがないとき」 or
   DAISUKI's 「ブレードハートを持つカードが2枚以下の場合」 is enqueued even
   when the condition is false at scan time (the re-yell can make it true).
   The C required a literal `yell_trigger` field to enqueue at all
   (rb_condition_requires_yell), which neither of those conditions carries,
   so both were silently dropped and the SelectAutoAbility ordering prompt
   never appeared. */
static int rb_condition_mentions_revealed(const Condition *c) {
    if (!c) return 0;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->key && !strcmp(f->key, "location") &&
            f->v.tag == RB_TAG_STR && f->v.s && !strcmp(f->v.s, "revealed_cards"))
            return 1;
        if (f->v.tag == RB_TAG_OBJVAR && f->v.cond &&
            rb_condition_mentions_revealed(f->v.cond)) return 1;
        if (f->v.tag == RB_TAG_ARRAY) {
            for (uint32_t j = 0; j < f->v.arr_n; j++)
                if (f->v.arr[j].tag == RB_TAG_OBJVAR && f->v.arr[j].cond &&
                    rb_condition_mentions_revealed(f->v.arr[j].cond)) return 1;
        }
    }
    return 0;
}

static int rb_queue_yell_ability(GameState *g, int pl, int cid, int ability_idx) {
    if (!g || pl < 0 || pl > 1 || cid < 0) return 0;
    Ability ab;
    if (!rb_decode_card_ability((uint32_t)cid, ability_idx, &ab)) return 0;
    int mentions_revealed = ab.effect && ab.effect->condition
                          && rb_condition_mentions_revealed(ab.effect->condition);
    if (!rb_ability_matches_trigger(&ab, "自動") || !ab.effect || !ab.effect->condition ||
        (!rb_condition_requires_yell(ab.effect->condition) && !mentions_revealed) ||
        rb_ability_is_invalidated(g, cid, "自動") ||
        rb_effect_is_ability_resolution_watcher(ab.effect)) {
        rb_free_ability(&ab);
        return 0;
    }
    int saved = g->activating_card;
    g->activating_card = cid;
    /* event_bus.rs:611-639 scan_cond_skip! -- a revealed_cards clause is NOT
       evaluated on the scan; the resolution evaluates it. */
    int passes = mentions_revealed ? 1 : rb_can_activate_effect(g, pl, ab.effect, cid);
    g->activating_card = saved;
    fprintf(stderr, "[YELL_QUEUE] cid=%d ability=%d passes=%d occurred=%d revealed=%d\n",
            cid, ability_idx, passes, g->yell_occurred, g->n_revealed);
    if (!passes) {
        rb_free_ability(&ab);
        return 0;
    }
    int key = rb_queue_key(cid, ability_idx);
    int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
    /* Rust abilities.rs:582-584 -- `skip_key == Some(num_key) &&
       same_batch_as_completed`. The batch half is NOT `key == just_completed_
       ability_key`: a DIFFERENT non-empty movement batch is a fresh event and
       may re-fire the ability (the turn-2+ budget case, abilities.rs:253-259).
       rb_just_completed_batch_matches returns TRUE when it holds no trusted
       snapshot — which is the pre-port behaviour — so this is a strict
       generalisation, not a swap. The scan batch for a yell is the current
       recently-moved list (abilities.rs:516-517). */
    if (key == g->just_completed_ability_key &&
        rb_just_completed_batch_matches(g, g->recently_moved, g->n_recently_moved)) {
        rb_free_ability(&ab);
        return 0;
    }
    if (rb_use_limit_reached(&g->queue, cid, ability_idx, limit, g->turn)) {
        rb_free_ability(&ab);
        return 0;
    }
    if (rb_batch_key_seen(g, key)) {
        rb_free_ability(&ab);
        return 0;
    }
    /* Queue depth is a REAL bound (RB_QUEUE_DEPTH entries cannot be exceeded and
       Rust has no equivalent queue either), so it still refuses. The batch-key
       capacity is NOT a bound and no longer refuses: see rb_batch_key_record. */
    if (g->queue.n_entries >= RB_QUEUE_DEPTH) {
        rb_free_ability(&ab);
        return 0;
    }
    rb_batch_key_record(g, key);
    rb_build_ability_queue_entry(g, cid, ability_idx, "",
                                  pl == 0 ? "p1" : "p2", "yell", NULL, 0, -1);
    /* MIGRATED (site 1 of 5). The enqueue-time `rb_record_use` +
       `rb_mark_entries_use_limit_recorded` pair that used to sit here is gone,
       both halves together. Rust never spends a use at enqueue:
       enqueue_printed_ability (abilities.rs:1282-1326) builds the entry with
       use_limit_recorded: false (abilities.rs:270) and records nothing, and the
       only writer of turn_limited_abilities_used is record_ability_use
       (abilities.rs:216-231), reached from resolution. This entry is now spent
       by the UseLimitPhase::Early record in pca_resolve_entry, at
       resolver.rs:1353's position (gates.rs:301-310) — which is BEFORE the
       effect, so the post-resolution re-scan can no longer re-enqueue it. */
    rb_free_ability(&ab);
    return 1;
}

int rb_queue_yell_auto_abilities(GameState *g, int pl) {
    if (!g || pl < 0 || pl > 1 || !g->yell_occurred) return 0;
    g->n_batch_triggered_keys = 0;
    const RbPlayer *P = &g->p[pl];
    int queued = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        if (P->stage[i] < 0) continue;
        for (int a = 0; a < rb_card_num_abilities((uint32_t)P->stage[i]); a++)
            queued += rb_queue_yell_ability(g, pl, P->stage[i], a);
    }
    for (int i = 0; i < P->success.n; i++)
        for (int a = 0; a < rb_card_num_abilities((uint32_t)P->success.cards[i]); a++)
            queued += rb_queue_yell_ability(g, pl, P->success.cards[i], a);
    for (int i = 0; i < P->live.n; i++)
        for (int a = 0; a < rb_card_num_abilities((uint32_t)P->live.cards[i]); a++)
            queued += rb_queue_yell_ability(g, pl, P->live.cards[i], a);
    for (int i = 0; i < P->hand.n; i++)
        for (int a = 0; a < rb_card_num_abilities((uint32_t)P->hand.cards[i]); a++)
            queued += rb_queue_yell_ability(g, pl, P->hand.cards[i], a);
    for (int i = 0; i < P->energy.n; i++)
        for (int a = 0; a < rb_card_num_abilities((uint32_t)P->energy.cards[i]); a++)
            queued += rb_queue_yell_ability(g, pl, P->energy.cards[i], a);
    return queued;
}

/* Mirror abilities.rs::condition_tree_group_names — first non-empty group
   filter. `group_names` arrives on the wire as an ARRAY of strings, so the
   scalar `rb_cond_get_str` never sees it; collect the members instead. */
#define RB_MAX_GROUP_NAMES 8
/* Condition-field scalar getter (RB_TAG_STR), also needed by the
   under-card constant pass in src/turn/triggers.c. */
const char *rb_cond_get_str(const Condition *c, const char *key) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, key)
            && c->fields[i].v.tag == RB_TAG_STR)
            return c->fields[i].v.s;
    return NULL;
}
int rb_condition_tree_group_names(const Condition *c, const char **out, int max) {
    if (!c || !out || max <= 0) return 0;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, "group_names")) continue;
        if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0]) {
            if (max > 0) { out[0] = f->v.s; return 1; }
            return 0;
        }
        if (f->v.tag == RB_TAG_ARRAY) {
            int n = 0;
            for (uint32_t j = 0; j < f->v.arr_n && n < max; j++)
                if (f->v.arr[j].tag == RB_TAG_STR && f->v.arr[j].s && f->v.arr[j].s[0])
                    out[n++] = f->v.arr[j].s;
            if (n > 0) return n;
        }
    }
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondValue *dv = &c->fields[i].v;
        if (dv->tag == RB_TAG_OBJVAR && dv->cond) {
            int n = rb_condition_tree_group_names(dv->cond, out, max);
            if (n) return n;
        }
        if (dv->tag == RB_TAG_ARRAY) {
            for (uint32_t j = 0; j < dv->arr_n; j++)
                if (dv->arr[j].tag == RB_TAG_OBJVAR && dv->arr[j].cond) {
                    int n = rb_condition_tree_group_names(dv->arr[j].cond, out, max);
                    if (n) return n;
                }
        }
    }
    return 0;
}

static int rb_effect_is_ability_resolution_watcher(const AbilityEffect *e) {
    /* Rust abilities.rs:1546-1549: trigger_type == "each_time" AND
       watches_ability_resolution == true. The decoded bool lands in the
       extras table as "true"/"false" (vm.c scalar tail), so read the
       field itself -- the previous Japanese-substring heuristic over the
       condition text both missed watchers whose condition does not spell
       能力が解決 and could veto non-watchers that merely mention it. */
    if (!e) return 0;
    const char *tt = NULL, *w = NULL;
    for (int i = 0; i < e->n_extra; i++) {
        if (e->extra_k[i] && !strcmp(e->extra_k[i], "trigger_type")) tt = e->extra_v[i];
        else if (e->extra_k[i] && !strcmp(e->extra_k[i], "watches_ability_resolution")) w = e->extra_v[i];
    }
    if (!tt || strcmp(tt, "each_time") != 0) return 0;
    return w && !strcmp(w, "true");
}

/* ── TAS scan helpers ──────────────────────────────────────────────── */

/* Mirror trigger.rs::trigger_instance_count (§9.7.2.1: how many standby entries
   one trigger event creates).

   1. state_change_condition with a from/to pair and no temporal look-back:
      ONE entry PER matching transition in the recently_state_changed window
      (「メンバーがウェイト状態になるたび、ブレードを得る」 PL!-PR-023-PR pays
      once per member turned wait, including several turned wait by one
      effect). Rust trigger.rs:516-544. The C returned 1 for every non-location
      condition, so a batch that turned two members wait enqueued ONE entry:
      no SelectAutoAbility ordering prompt where Rust raises one (measured:
      maki_optional_self_wait_cost_opponent_own_wait_test, PL!-pb1-015-R ab#1
      matched=2 in batch of 2) and one blade where Rust grants two.
   2. card_count/location_condition with source "preceding_moved", OR an
      each_time effect whose condition names a concrete source zone: one entry
      PER matching moved card (filters card_type / group_names / heart_colors),
      with the batch-pattern exceptions (count==1 && operator ">=", self_target).
      Rust trigger.rs:545-613.
   3. Everything else: 1. */
static char rb_tstate_char(const char *s) {
    if (!s) return 'o';
    if (!strcmp(s, "active")) return 'a';
    if (!strcmp(s, "wait")) return 'w';
    if (!strcmp(s, "rest")) return 'r';
    return 'o';
}

static const Condition *rb_cond_nested(const Condition *c, const char *key) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->key && !strcmp(f->key, key) && f->v.tag == RB_TAG_OBJVAR && f->v.cond)
            return f->v.cond;
    }
    return NULL;
}

static int rb_trigger_instance_count(const int *moved_cards, int n_moved,
                                     const AbilityEffect *effect,
                                     const GameState *g) {
    if (!effect) return 1;
    const Condition *condition = effect->condition;
    if (!condition) return 1;

    /* trigger.rs:516-544 -- state_change_condition from/to pair. Rust's
       get_from_state/get_to_state fall back to trigger_event. */
    if (condition->variant == RB_COND_STATE) {
        const char *from = rb_cond_get_str(condition, "from_state");
        const char *to   = rb_cond_get_str(condition, "to_state");
        const char *temporal = rb_cond_get_str(condition, "temporal");
        if (!from || !*from || !to || !*to) {
            const Condition *te = rb_cond_nested(condition, "trigger_event");
            if (te) {
                if (!from || !*from) from = rb_cond_get_str(te, "from_state");
                if (!to || !*to)     to   = rb_cond_get_str(te, "to_state");
                if (!temporal || !*temporal) temporal = rb_cond_get_str(te, "temporal");
            }
        }
        /* Rust: from.is_some_and(match) && to.is_some_and(match) -- BOTH must
           be present; a one-sided pair counts nothing and falls back to 1.
           A temporal look-back (「このターン中に…」) counts its own members,
           not this batch, so it also returns 1 here. */
        if ((!from || !*from) || (!to || !*to) || (temporal && *temporal)) return 1;
        char fc = rb_tstate_char(from), tc = rb_tstate_char(to);
        int matched = 0;
        for (int i = 0; i < g->n_recently_state_changed; i++) {
            int cid = g->recently_state_changed[i];
            if (cid < 0) continue;
            if (g->recently_state_changed_from[i] != fc) continue;
            if (g->recently_state_changed_to[i] != tc) continue;
            int on_stage = 0;
            for (int pl = 0; pl < 2 && !on_stage; pl++)
                for (int s = 0; s < RB_STAGE_SIZE; s++)
                    if (g->p[pl].stage[s] == cid) { on_stage = 1; break; }
            if (!on_stage) continue;
            matched++;
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[TRIGGER_MULT] state_change %s->%s matched=%d in batch of %d\n",
                    from, to, matched, g->n_recently_state_changed);
        return matched > 1 ? matched : 1;
    }

    /* trigger.rs:545-562 -- location branch: preceding_moved, or an each_time
       effect whose condition names a concrete source zone (per-card). */
    int is_each_time = 0;
    for (int i = 0; i < effect->n_extra; i++)
        if (effect->extra_k[i] && !strcmp(effect->extra_k[i], "trigger_type") &&
            effect->extra_v[i] && !strcmp(effect->extra_v[i], "each_time"))
            is_each_time = 1;
    const char *src = rb_cond_get_str(condition, "source");
    if (!src || !*src) {
        const Condition *te = rb_cond_nested(condition, "trigger_event");
        if (te) src = rb_cond_get_str(te, "source");
    }
    int per_card_each_time = is_each_time && src && *src && strcmp(src, "preceding_moved") != 0;
    if (condition->variant != RB_COND_LOCATION) return 1;
    if ((!src || strcmp(src, "preceding_moved") != 0) && !per_card_each_time) return 1;
    const char *ct = rb_cond_get_str(condition, "card_type");
    /* heart_colors is a TAG_ARRAY on multi-colour conditions; the old
       TAG_STR-only rb_cond_get_str returned NULL and silently dropped
       the colour filter (audit_fields row 6b). Collect every element. */
    const char *hc_list[8]; int n_hc = 0;
    const char *gn_list[8]; int n_gn = 0;
    for (uint32_t fi = 0; fi < condition->n_fields; fi++) {
        const CondField *f = &condition->fields[fi];
        if (!f->key) continue;
        if (!strcmp(f->key, "heart_colors")) {
            if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0] && n_hc < 8)
                hc_list[n_hc++] = f->v.s;
            else if (f->v.tag == RB_TAG_ARRAY)
                for (uint32_t j = 0; j < f->v.arr_n && n_hc < 8; j++)
                    if (f->v.arr[j].tag == RB_TAG_STR && f->v.arr[j].s && f->v.arr[j].s[0])
                        hc_list[n_hc++] = f->v.arr[j].s;
        } else if (!strcmp(f->key, "group_names")) {
            if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0] && n_gn < 8)
                gn_list[n_gn++] = f->v.s;
            else if (f->v.tag == RB_TAG_ARRAY)
                for (uint32_t j = 0; j < f->v.arr_n && n_gn < 8; j++)
                    if (f->v.arr[j].tag == RB_TAG_STR && f->v.arr[j].s && f->v.arr[j].s[0])
                        gn_list[n_gn++] = f->v.arr[j].s;
        }
    }
    int matching = 0;
    for (int i = 0; i < n_moved; i++) {
        int cid = moved_cards[i];
        if (cid < 0) continue;
        if (ct && !rb_card_matches_type(cid, ct)) continue;
        if (n_gn > 0) {
            int gok = 0;
            for (int q = 0; q < n_gn && !gok; q++)
                if (rb_card_matches_group_str(cid, gn_list[q])) gok = 1;
            if (!gok) continue;
        }
        if (n_hc > 0 && !rb_card_matches_heart_colors(cid, hc_list, n_hc)) continue;
        matching++;
    }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[TRIGGER_MULT] per_card_each_time=%d matched=%d in batch of %d\n",
                per_card_each_time, matching, n_moved);
    if (matching <= 1) return matching;
    /* abilities.rs:938 -- "count == 1 && operator >=" is a batch pattern. */
    int count = rb_cond_get_int(condition, "count", -1);
    const char *op = rb_cond_get_str(condition, "operator");
    if (!per_card_each_time && count == 1 && op && !strcmp(op, ">=")) return 1;
    /* abilities.rs:941-942 */
    if (!per_card_each_time && rb_cond_get_bool(condition, "self_target", 0)) return 1;
    return matching;
}

/* ── Queue helpers ──────────────────────────────────────────────────── */

static int rb_queue_key(int cid, int a) {
    return (cid << 16) | (a & 0xFFFF);
}

/* ── Stage card IDs ─────────────────────────────────────────────────── */

int rb_stage_card_ids(const GameState *g, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    int n = 0;
    for (int pl = 0; pl < 2; pl++)
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[pl].stage[i] >= 0 && n < max)
                out_ids[n++] = g->p[pl].stage[i];
    return n;
}

/* ── Card search ────────────────────────────────────────────────────── */

int rb_search_player_zones_for_card(const GameState *g, int pl, int card_no, int *found_cid) {
    if (!g || !found_cid) return -1;
    const RbPlayer *P = &g->p[pl];
    for (int i = 0; i < P->hand.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->hand.cards[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->hand.cards[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int cid = P->stage[i];
        if (cid < 0) continue;
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) {
            if (c.card_no_idx == card_no) { *found_cid = cid; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->discard.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->discard.cards[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->discard.cards[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->live.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->live.cards[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->live.cards[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    for (int i = 0; i < P->success.n; i++) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)P->success.cards[i], &c)) {
            if (c.card_no_idx == card_no) { *found_cid = P->success.cards[i]; rb_free_card(&c); return 1; }
            rb_free_card(&c);
        }
    }
    return 0;
}

int rb_find_card_by_number_for_player(const GameState *g, int pl, int card_no, int *found_cid) {
    if (!g || !found_cid) return -1;
    if (rb_search_player_zones_for_card(g, pl, card_no, found_cid) > 0) return 1;
    int other = pl ^ 1;
    if (rb_search_player_zones_for_card(g, other, card_no, found_cid) > 0) return 1;
    return 0;
}

/* ── Group counting ─────────────────────────────────────────────────── */

int rb_distinct_stage_groups(const GameState *g, int pl) {
    static const char *CANON[5] = {"μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"};
    const RbPlayer *P = &g->p[pl];
    int count = 0;
    for (int gi = 0; gi < 5; gi++) {
        int matched = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int cid = P->stage[s];
            if (cid != RB_EMPTY_SLOT && rb_card_matches_group_str(cid, CANON[gi])) {
                matched = 1; break;
            }
        }
        if (matched) count++;
    }
    return count;
}

/* ── Effective activation cost ──────────────────────────────────────── */

/* cost.c: energy_count_any() — the PayEnergy amount actually charged, folded
   from BOTH wire spellings ("energy_count" and "energy"). Defined in
   src/ability/cost.c and absent from include/rabuka.h, so it is declared with
   the same extern pattern resolver.c:47 already uses. */
extern int rb_cost_energy_count_any(const AbilityEffect *e);

/* card.rs:1467 AbilityEffect::effective_energy_cost_total — the SINGLE source
   of truth for affordability AND display (abilities.rs:2842-2854 routes
   effective_activation_cost_for straight into it, and game_setup.c:1007
   gates the Main-phase offer on the result).

       if action == PayEnergy {
           let printed  = self.energy_count_any().or(self.count).unwrap_or(0);
           let reduction = self.cost_reduction_per_group
                               .unwrap_or(0).saturating_mul(groups_on_stage);
           return printed.saturating_sub(reduction);
       }
       self.compound.actions.iter().fold(0u8, |acc, s|
           acc.saturating_add(s.effective_energy_cost_total(groups_on_stage)))

   The previous body was `cost->count - groups_on_stage`, which diverged from
   that in four ways, each of them load-bearing:

     1. IT NEVER READ energy_count_any(). A PayEnergy cost states its amount in
        the energy_count/energy field, and `count` on a cost step is a TARGET
        quantity (card.rs:1427-1429), so a cost that carried a real
        energy_count and no count priced at 0.
     2. IT SUBTRACTED THE RAW GROUP COUNT instead of
        cost_reduction_per_group x groups. 園田海未 PL!-bp5-004-R＋ (Q228)
        prints 「グループ名1種類につきE減る」 with cost_reduction_per_group = 1
        and a printed 4E over four distinct groups: Rust yields 4 - 1x4 = 0,
        the old body yielded 4 - 4 = 0 by coincidence, but a card whose
        per-group figure is not 1 (or whose printed cost is under the group
        count) diverged immediately.
     3. IT IGNORED COMPOUND CHILDREN. A sequential cost such as 村野さやか
        PL!-bp1-002-R ([PayEnergy 2, MoveCards self->waitroom]) is not itself
        a PayEnergy step, so the old body read `count` off the SEQUENTIAL
        node and returned a single number for the whole block. Rust sums the
        pay_energy sub-steps.
     4. `groups_on_stage` is the caller's group count, already distinct over
        the five canonical groups (rb_distinct_stage_groups, abilities.rs:
        2816-2836). It is a multiplier here, never the reduction itself. */
static int effective_energy_cost_total(const AbilityEffect *cost, int groups_on_stage) {
    if (!cost) return 0;
    if (cost->action && !strcmp(cost->action, "pay_energy")) {
        /* energy_count_any().or(count).unwrap_or(0): the decoded energy amount
           wins, `count` is the fallback, absent is 0. */
        int printed = rb_cost_energy_count_any(cost);
        if (printed < 0) printed = (cost->count >= 0) ? cost->count : 0;
        if (printed < 0) printed = 0;
        /* saturating_mul on the reduction, saturating_sub on the result. */
        int per_group = cost->cost_reduction_per_group > 0
                            ? cost->cost_reduction_per_group : 0;
        int64_t reduction = (int64_t)per_group * (int64_t)groups_on_stage;
        if (reduction > 255) reduction = 255;
        int64_t effective = (int64_t)printed - reduction;
        if (effective < 0) effective = 0;
        if (effective > 255) effective = 255;
        return (int)effective;
    }
    /* compound.actions fold. The C spells `compound.actions` as child[] (the
       same recursion game_setup.c:944-947 uses for the unreduced
       energy_cost_total twin), so this is deliberately the identical walk. */
    int total = 0;
    for (int i = 0; i < cost->n_child; i++)
        total = rb_saturate_u8(total + effective_energy_cost_total(cost->child[i],
                                                                   groups_on_stage));
    return total;
}

int rb_effective_activation_cost_for(const GameState *g, int actor,
                                     const AbilityEffect *cost, int groups_on_stage) {
    (void)g; (void)actor;  /* card.rs:1467 is a pure function of (cost, groups). */
    return effective_energy_cost_total(cost, groups_on_stage);
}

int rb_effective_activation_cost(const GameState *g, int actor, const AbilityEffect *cost) {
    int groups = rb_distinct_stage_groups(g, actor);
    return rb_effective_activation_cost_for(g, actor, cost, groups);
}

/* ── Target resolution ──────────────────────────────────────────────── */

/* Mirror GameState::resolve_master_id (engine/src/core/game_state/
 * abilities.rs:2910-2916). The master is NOT the turn's active player:
 *
 *     fn resolve_master_id(&self) -> Option<&str> {
 *         self.ability_master_id().or_else(|| {
 *             self.activating_card
 *                 .and_then(|cid| self.owner_of_card(cid))
 *                 .map(|p| p.id.as_str())
 *         })
 *     }
 *
 * `ability_master_id()` (abilities.rs:2900-2904) is the CURRENT QUEUE ENTRY's
 * `player_id`. `g->active` is the turn player, which is a different seat
 * whenever an ability driven by the opponent resolves on this player's turn.
 *
 * This was the whole of 「自分と相手はそれぞれ、自身の控え室から…�� for
 * PL!N-bp4-007-R＋ (Setsuna, 双方のプレイヤー retrieval): the effect carries
 * target="both", so rb_misc_handle_both_targets (misc.c:2209, Rust
 * target.rs:81-154) splits it into a "self" arm and an "opponent" arm and each
 * arm re-resolves its target through here. With master = g->active = 0, BOTH
 * arms resolved "self" to seat 0 and "opponent" to seat 1 — so the arm that was
 * supposed to be the MASTER's retrieved the OPPONENT's waitroom card, and the
 * arm that was supposed to be the OPPONENT's retrieved nothing (its arm found
 * the wrong zone, and after the first answer the parked arm's prompt was
 * already gone).
 *
 * Rust's line for the order that matters:
 *   abilities.rs:2900-2904  ability_master_id  -> entry.player_id  (FIRST)
 *   abilities.rs:2911-2914  owner_of_card(activating_card)       (fallback)
 */
static int rb_master_seat(const GameState *g) {
    if (!g) return -1;
    int cur = g->queue.cur;
    /* Rust's current_entry() during a prompt IS the WaitingForChoice entry
       (queue.rs QueueState::WaitingForChoice { entry_index }), which the C
       keeps as choice_entry. `cur` is the drain's scan position and can name
       a different entry while an answer resolves; parity_cce_gaps a8 measured
       exactly that (cur named the p2 watcher, choice_entry the p1 prompt
       owner). Prefer the prompt's own entry whenever one is pending. */
    if (g->queue.has_pending && g->queue.choice_entry >= 0 &&
        g->queue.choice_entry < g->queue.n_entries)
        cur = g->queue.choice_entry;
    if (cur >= 0 && cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[cur].player_id;
        if (pid && !strcmp(pid, "p1")) return 0;
        if (pid && !strcmp(pid, "p2")) return 1;
    }
    return rb_owner_of_card(g, g->activating_card);
}

int rb_resolve_master_id(const GameState *g) {
    return rb_master_seat(g);
}

int rb_resolve_target_player(const GameState *g, const char *target) {
    /* Mirror resolve_target_player (abilities.rs:2962-2981), which takes the
     * same master as the mut twin. The old body passed NULL for the master,
     * which is the "master is never p2" case — true for a p1-driven ability and
     * false for every p2-driven one. */
    return rb_target_player_index(target,
                                 (g && rb_master_seat(g) == 1) ? "p2" : NULL);
}

RbPlayer *rb_resolve_target_player_mut(GameState *g, const char *target) {
    if (!g) return NULL;
    int master_p2 = (rb_master_seat(g) == 1);
    if (target && !strcmp(target, "self"))
        return master_p2 ? &g->p[1] : &g->p[0];
    if (target && !strcmp(target, "opponent"))
        return master_p2 ? &g->p[0] : &g->p[1];
    return &g->p[0];
}

/* ── Loop detection ─────────────────────────────────────────────────── */

/* FNV-1a fold of one value into the running fingerprint. */
static uint64_t rb_hash_mix(uint64_t h, uint64_t v) {
    h ^= v;
    h *= 1099511628211ULL;
    return h;
}

/* Fold a whole card collection: its LENGTH then the ORDERED card ids, the
 * same shape as Rust's `Vec<i16>::hash` (length first, then each element). */
static uint64_t rb_hash_bag(uint64_t h, const RbBag *b) {
    h = rb_hash_mix(h, (uint64_t)b->n);
    for (int i = 0; i < b->n; i++)
        h = rb_hash_mix(h, (uint64_t)(b->cards[i] & 0xFFFFFFFFu));
    return h;
}

/* Mirror GameState::generate_state_hash (engine/src/core/game_state/
 * abilities/loop_detect.rs:104): turn_number, current_phase,
 * current_turn_phase, then the ordered card-id vectors of every zone for both
 * players (hand, main deck, energy deck, energy zone, waitroom, live, success,
 * stage, under-cards), then the modifier/effect lengths, mulligan + live
 * selections and rps_winner.
 *
 * This used to push only zone LENGTHS (P->hand.n, ...) and stage ids, never
 * the card ids and never g->phase. With the history slot widened to 64 bits
 * that became a live false positive: swapping one card for another in a
 * same-length hand, or advancing a phase with an unchanged board, read as a
 * repetition. (parity_rules_extra b_latent_fingerprint_omits_card_ids/_phase.)
 *
 * Rust hashes `mods.orientation_modifiers.len()`; the C orientation ledger is
 * a fixed array with no length, so its per-card values are folded instead --
 * same information, and equality-only semantics make the exact values
 * irrelevant. `current_turn_phase` is derived in C (RbGscTurnPhase), not a
 * stored field, so it is hashed through its accessor.
 */
static uint64_t rb_generate_state_hash(const GameState *g) {
    uint64_t h = 1469598103934665603ULL;
    h = rb_hash_mix(h, (uint64_t)g->turn);
    h = rb_hash_mix(h, (uint64_t)g->phase);
    h = rb_hash_mix(h, (uint64_t)rb_gsc_current_turn_phase(g));
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        h = rb_hash_bag(h, &P->hand);
        h = rb_hash_bag(h, &P->deck);
        h = rb_hash_bag(h, &P->energy_deck);
        h = rb_hash_bag(h, &P->energy);
        h = rb_hash_bag(h, &P->discard);
        h = rb_hash_bag(h, &P->live);
        h = rb_hash_bag(h, &P->success);
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            h = rb_hash_mix(h, (uint64_t)(P->stage[s] & 0xFFFFFFFFu));
            h = rb_hash_bag(h, &P->under_cards[s]);
        }
    }
    /* Rust: mods.orientation_modifiers.len(). Fold the C ledger's values.
       Skip zero bytes (4 cards per byte) to avoid 4,096 per-card probes. */
    for (int bi = 0; bi < (RB_MAX_CARD_IDS + 3) / 4; bi++) {
        uint8_t byte = g->mods.orientation[bi];
        if (!byte) continue;
        int base = bi << 2;
        for (int k = 0; k < 4 && base + k < RB_MAX_CARD_IDS; k++) {
            int o = (byte >> (k * 2)) & 3;
            if (o) h = rb_hash_mix(h, (uint64_t)(base + k) * 3u + (uint64_t)o);
        }
    }
    h = rb_hash_mix(h, (uint64_t)g->n_prohibition_effects);
    h = rb_hash_mix(h, (uint64_t)g->n_temp_effects);
    h = rb_hash_mix(h, (uint64_t)g->mulligan_selecting[0]);
    h = rb_hash_mix(h, (uint64_t)g->mulligan_selecting[1]);
    h = rb_hash_mix(h, (uint64_t)g->rps_winner);
    return h;
}

int rb_check_permanent_loop(GameState *g) {
    if (!g) return 0;
    uint64_t h = rb_generate_state_hash(g);
    for (int i = 0; i < g->n_game_state_history; i++)
        if ((uint64_t)g->game_state_history[i] == h) { g->loop_detected = 1; return 1; }
    int cap = (int)(sizeof(g->game_state_history)/sizeof(g->game_state_history[0]));
    if (g->n_game_state_history < cap)
        /* Store the FULL 64-bit fingerprint. This was `= (int)h` -- a 32-bit
           truncation into the (already corrected) uint64_t array -- so the
           comparison above, which casts the stored value back to uint64_t,
           could only match when the hash happened to fit in 31 bits. Measured:
           an immediately repeated, otherwise identical state failed to be
           recognised as a repetition (parity_rules_extra b_loop_*). */
        g->game_state_history[g->n_game_state_history++] = h;
    return 0;
}



int rb_is_loop_detected(const GameState *g) {
    return g ? g->loop_detected : 0;
}

/* ── Replacement effects ────────────────────────────────────────────── */

void rb_add_replacement_effect(GameState *g, int card_id, int player_id,
                               const char *original_event,
                               const AbilityEffect *replacement_effects,
                               int n_replacement, int is_choice_based) {
    if (!g || !original_event) return;
    if (g->n_replacement_effects >= RB_MAX_REPLACEMENT_EFFECTS) return;
    RbReplacementEffect *re = &g->replacement_effects[g->n_replacement_effects];
    re->card_id = card_id;
    re->player_id = player_id;
    snprintf(re->original_event, sizeof(re->original_event), "%s", original_event);
    re->is_choice_based = is_choice_based ? 1 : 0;
    re->applied_this_event = 0;
    /* Rust keeps the alternate bodies on the registration itself
       (replacement_effects: Vec<AbilityEffect>, replacement.rs:125-131). The C
       parks ONE body per registration in rules.c's table, in registration
       order, so registration index == body index. A registration that cannot
       park its body is REFUSED rather than stored body-less: a stored one
       would shift every later index onto the wrong body. Only the FIRST body is
       parked because every corpus registration carries one. */
    if (replacement_effects && n_replacement > 0 &&
        rb_rules_park_replacement_body(g, replacement_effects) < 0)
        return;
    g->n_replacement_effects++;
}

void rb_reset_replacement_effect_flags(GameState *g) {
    if (!g) return;
    for (int i = 0; i < g->n_replacement_effects; i++)
        g->replacement_effects[i].applied_this_event = 0;
}

void rb_mark_replacement_effect_applied(GameState *g, int card_id) {
    if (!g) return;
    for (int i = 0; i < g->n_replacement_effects; i++)
        if (g->replacement_effects[i].card_id == card_id)
            g->replacement_effects[i].applied_this_event = 1;
}

/* ── Turn/live state reset ──────────────────────────────────────────── */

void rb_set_opponent_live_success(GameState *g, int no_excess_heart) {
    if (!g) return;
    int pl = g->active;
    int opp = rb_opponent_id(pl);
    g->live_success[opp] = 1;
    if (opp == 0) g->p1_live_success_no_excess = no_excess_heart;
    else g->p2_live_success_no_excess = no_excess_heart;
}

void rb_reset_change_flags(GameState *g) {
    if (!g) return;
    g->position_change_occurred_this_turn = 0;
    g->formation_change_occurred_this_turn = 0;
    g->opponent_live_success_this_turn = 0;
    g->p1_live_success_no_excess = 0;
    g->p2_live_success_no_excess = 0;
    g->self_live_surplus_count = 0;
    g->opponent_live_surplus_count = 0;
    g->live_surplus_ready_this_turn = 0;
    g->last_wait_to_active_count = 0;
    g->n_recently_state_changed = 0;
}

/* ── Choice context injection ────────────────────────────────────────── */

/* Rust core/game_state/abilities.rs:2560-2564 --
     let normalized = match raw_pid.as_str() {
         "player1" => "p1",
         "player2" => "p2",
         _ => raw_pid.as_str(),
     };
   The `_` arm passes the empty string through UNCHANGED, which matters: the
   dummy entry queue.rs:367-409 pushes has an empty player_id on purpose, and the
   old C body substituted a hard "p1" there, which would have satisfied the leak
   filter at engine/src/game/web_server.rs:1243 for the WRONG seat. */
static const char *choice_seat_wire(const char *pid, char *buf, size_t n)
{
    if (n == 0) return "";
    if (!strcmp(pid, "player1"))      snprintf(buf, n, "p1");
    else if (!strcmp(pid, "player2")) snprintf(buf, n, "p2");
    else                             snprintf(buf, n, "%s", pid);
    return buf;
}

/* The SECOND `choice_player_id` producer — Rust
 * core/game_state/abilities.rs:2828-2846, the `else` arm of
 * `inject_choice_ability_context`:
 *
 *     } else if let Some(choice) = self.ability_queue.is_waiting_for_choice() {
 *         if let Choice::SelectAutoAbility { ref player_id, .. }
 *         | Choice::SelectLiveSuccess { ref player_id, .. } = choice {
 *             let normalized = match player_id.as_str() {
 *                 "player1" => "p1", "player2" => "p2", _ => player_id.as_str(),
 *             };
 *             obj.insert("choice_player_id".into(), ...normalized...);
 *         }
 *     }
 *
 * It is reached when `entry_ref` is None, i.e. `current_entry()` yielded no
 * entry — which in Rust is Idle and WaitingForAutoAbilityChoice
 * (ability/queue.rs:234-242). Both C states exist and both were mapped to
 * `return` with an EMPTY string, so the seat that owns an auto-ability-ordering
 * or live-success prompt was never named. web_server.rs:1243 DROPS the whole
 * `pending_choice` object when `choice_player_id` is missing, so on that path
 * the prompt is invisible to BOTH seats and the game waits for an answer that
 * can never arrive. The C's "" was the safe direction and the wrong answer.
 *
 * THE CHOICE'S OWN OWNER. Rust reads `Choice::SelectAutoAbility::player_id`, an
 * `Option<String>`. The C has no such field: RbFullChoice (rabuka.h:1156) has
 * no player_id member and `rb_full_choice_to_header` (types.c:515-541) copies
 * no such key into RbChoice, whose seat field is `actor` (rabuka.h:1001,
 * "0=p1, 1=p2 - which player made the choice"). That IS the same datum: the
 * Choice names the seat that must answer it, and
 * rb_queue_pause_for_auto_ability_choice (ability_queue.c:714-722) stamps
 * `queue.actor = g->active` for exactly this prompt. So the faithful C reading
 * is `queue.pending.actor`, with `queue.actor` as the documented fallback for a
 * pending choice whose own `actor` was never set. types.c:525 collapses
 * `RB_CC_SELECT_LIVE_SUCCESS` into `RB_CHOICE_SELECT_AUTO_ABILITY`, so ONE kind
 * test covers both Rust variants — that collapse is the reason this arm is
 * implementable at all in the C.
 *
 * Returns "" when Rust would have inserted nothing: no current entry AND no
 * waiting choice, or a waiting choice that is neither SelectAutoAbility nor
 * SelectLiveSuccess. */
static const char *rb_choice_owning_seat(const GameState *g, char *buf, size_t n) {
    if (n == 0) return "";
    buf[0] = '\0';
    if (!g) return buf;
    /* Rust: `else if let Some(entry) = entry_ref { .. }` must have FAILED for this
       arm to run. A live current entry is handled by the 2679-2717 producer. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) return buf;
    /* Rust: `self.ability_queue.is_waiting_for_choice()` (queue.rs:208-214). */
    if (!g->queue.has_pending || g->queue.state != RB_QUEUE_AWAITING_CHOICE)
        return buf;
    /* Rust: only the two variants that carry a `player_id`. */
    if (g->queue.pending.kind != RB_CHOICE_SELECT_AUTO_ABILITY) return buf;
    int seat = (g->queue.pending.actor == 0 || g->queue.pending.actor == 1)
                   ? g->queue.pending.actor
                   : g->queue.actor;
    if (seat != 0 && seat != 1) return buf;
    snprintf(buf, n, "p%d", seat + 1);
    return buf;
}

void rb_inject_choice_ability_context(GameState *g, char *json_buf, size_t buf_sz) {
    if (!json_buf || buf_sz == 0) return;
    json_buf[0] = '\0';
    if (!g) return;
    /* The `else` arm runs FIRST and yields "" whenever the entry arm applies, so
       the two producers cannot both fire. */
    char owner[16];
    rb_choice_owning_seat(g, owner, sizeof owner);
    if (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) {
        /* Rust abilities.rs:2828-2846 — the else arm. The only key it inserts is
           choice_player_id; everything else belongs to the entry arm below. */
        if (owner[0]) snprintf(json_buf, buf_sz,
                               "{\"choice_player_id\":\"%s\"}", owner);
        return;
    }
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    int cid = e->card_id;
    const char *card_no = "";
    const char *ability_text = "";
    const char *card_name = "";
    int has_card = 0;
    if (cid >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)cid, &c)) {
            card_no = "";
            ability_text = c.ability && c.ability->full_text ? c.ability->full_text : "";
            card_name = c.name ? c.name : "";
            has_card = 1;
            rb_free_card(&c);
        }
    }
    /* Rust core/game_state/abilities.rs:2559-2568 --
         let raw_pid = entry.choice_player_id.as_ref().unwrap_or(&entry.player_id);
         let normalized = match raw_pid.as_str() {
             "player1" => "p1",
             "player2" => "p2",
             _ => raw_pid.as_str(),
         };
         obj.insert("choice_player_id".into(), serde_json::Value::String(normalized.to_string()));

       The C read `e->player_id` and NEVER `e->choice_player_id`, so every
       ROUTED choice was reported to the client as the ABILITY OWNER: the G1/G3
       opponent routing (ability_queue.c:569-573, queue.rs:340-352), the
       `choice_maker` arm (queue.rs:340-352 / choice.rs:142-152) and the
       live-success zone arm (live.rs:1577) all stamp the field, and none of
       them changed what this function emitted. The `"p1"` fallback for an empty
       id was a second, separate fabrication -- Rust's `match` normalises `""`
       to `""`, and the dummy entry queue.rs:367-409 pushes has an empty
       player_id on purpose. */
    const char *pid = e->choice_player_id[0] ? e->choice_player_id : e->player_id;
    char norm[16];
    choice_seat_wire(pid, norm, sizeof norm);
    snprintf(json_buf, buf_sz,
        "{\"card_no\":\"%s\",\"ability_text\":\"%s\",\"card_name\":\"%s\","
        "\"choice_player_id\":\"%s\",\"card_id\":%d}",
        card_no, ability_text, card_name, norm, cid);
}

/* The SAME value, as the single accessor every caller should use.
 *
 * Rust has no second copy of this expression: `inject_choice_ability_context`
 * (abilities.rs:2483-...) builds the object and
 * `get_pending_choice_json` (abilities.rs:2475-2480) merges it, so the key and
 * its value have exactly one producer. The C needed a second one because
 * src/web_server.c's `append_pending_choice` — the actual wire — never called
 * `rb_inject_choice_ability_context` and emitted no such key at all; see
 * PARITY_CHECKLIST.md for the full finding.
 *
 * IT LIVES HERE, NOT IN web_server.c, ON PURPOSE: the Makefile links
 * src/web_server.o ONLY into $(WEB_TARGET) (Makefile:100-102) and not into
 * OBJ_LIB, so no tests/test_*.c binary can reach a symbol defined there —
 * linking one fails with an undefined reference. game_state_abilities.c IS in
 * OBJ_LIB, so this is the placement that makes the routing observable from a
 * suite at all. web_server.c declares it file-scope, exactly as
 * src/turn/triggers.c:6-16 does for rb_check_effect_position. */
const char *rb_wire_pending_choice_player_id(const GameState *g)
{
    static char norm[16];
    static char owner[16];
    const char *pid = "";
    if (g) {
        /* The `else` arm (Rust abilities.rs:2828-2846) first: it yields "" when a
           current entry exists, so it can never shadow the entry producer. */
        rb_choice_owning_seat(g, owner, sizeof owner);
        if (owner[0])
            return choice_seat_wire(owner, norm, sizeof norm);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
            pid = e->choice_player_id[0] ? e->choice_player_id : e->player_id;
        }
    }
    return choice_seat_wire(pid, norm, sizeof norm);
}

/* ── Ability Queue Entry Accessors ──────────────────────────────────── */

int rb_entry_has_pending_choice(const GameState *g) {
    return g ? g->queue.has_pending : 0;
}

/* NOTE: rb_get_pending_choice lives in src/ability/choice.c (single owner;
   deleted duplicate here 2026-09-14). */

/* ── Entry ability accessors: memory safety (was: use-after-free) ──────
 *
 * These three accessors used to decode the current entry's Ability, stash
 * `ab.cost` / `ab.effect` (or a `->destination` string), call rb_free_ability()
 * on the whole tree and then RETURN A POINTER INTO THE FREED TREE. Every
 * dereference by the callers was undefined behaviour on freed heap, not a
 * cosmetic bug.
 *
 * Two shapes fix it:
 *
 *  1. Copy-out (preferred, no shared state at all) -- `rb_entry_ability_copy`
 *     and `rb_entry_destination_copy` below. The caller owns the result and
 *     releases it with the existing rb_free_ability() cleanup. New code should
 *     use these.
 *
 *  2. The legacy `const AbilityEffect *` accessors keep their signatures --
 *     they have 9 call sites in choice.c / cost.c / move.c, none of which live
 *     in this file -- but are now backed by a per-GameState KEEP-ALIVE RING.
 *     Every call decodes a FRESH ability into the next ring slot, so the tree a
 *     caller holds stays owned by the GameState and is only released when the
 *     ring wraps. Lifetime contract for these: a returned pointer stays valid
 *     for RB_ENTRY_KEEPALIVE_SLOTS-1 further entry-accessor calls (4 in
 *     practice; the deepest observed nesting is 2). It is per-GameState, never
 *     static or thread-local, so two live GameStates never alias each other.
 *     RB_ENTRY_KEEPALIVE_SLOTS itself lives in include/rabuka.h (the ring is
 *     embedded in GameState). */

/* Resolve (card_id, ability_idx) of the current queue entry. Returns 0 when
   there is no current entry or it has no card. */
static int rb_entry_current_target(const GameState *g, int *out_cid, int *out_aidx) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    int cid = g->queue.entries[g->queue.cur].card_id;
    if (cid < 0) return 0;
    if (out_cid) *out_cid = cid;
    if (out_aidx) *out_aidx = g->queue.entries[g->queue.cur].ability_idx;
    return 1;
}

/* Decode (cid, aidx) into the next keep-alive slot, releasing the slot this
   ring is about to reuse. Returns NULL when the ability cannot be decoded. */
static Ability *rb_entry_keepalive_decode(const GameState *cg, int cid, int aidx) {
    GameState *g = (GameState *)cg; /* the keep-alive ring is GameState state */
    if (!g) return NULL;
    int slot = g->entry_keepalive_next;
    if (g->entry_keepalive_used[slot]) {
        rb_free_ability(&g->entry_keepalive[slot]);
        g->entry_keepalive_used[slot] = 0;
    }
    g->entry_keepalive_next = (slot + 1) % RB_ENTRY_KEEPALIVE_SLOTS;
    memset(&g->entry_keepalive[slot], 0, sizeof(g->entry_keepalive[slot]));
    if (!rb_decode_card_ability((uint32_t)cid, aidx, &g->entry_keepalive[slot]))
        return NULL;
    g->entry_keepalive_used[slot] = 1;
    return &g->entry_keepalive[slot];
}

const AbilityEffect *rb_entry_cost(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const Ability *ab = rb_entry_keepalive_decode(g, cid, aidx);
    return ab ? ab->cost : NULL;
}

const AbilityEffect *rb_entry_effect(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const Ability *ab = rb_entry_keepalive_decode(g, cid, aidx);
    return ab ? ab->effect : NULL;
}

/* Cost destination while the effect has not started, else the effect
   destination (unchanged semantics; now a single decode of a live tree). */
const char *rb_entry_destination(const GameState *g) {
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return NULL;
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    const Ability *ab = rb_entry_keepalive_decode(g, cid, aidx);
    if (!ab) return NULL;
    if (!e->effect_started && ab->cost && ab->cost->destination)
        return ab->cost->destination;
    return ab->effect ? ab->effect->destination : NULL;
}

/* ── Copy-out accessors (preferred; caller frees with rb_free_ability) ── */

int rb_entry_ability_copy(const GameState *g, Ability *out) {
    if (!out) return 0;
    memset(out, 0, sizeof(*out));
    out->use_limit = -1;
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return 0;
    return rb_decode_card_ability((uint32_t)cid, aidx, out);
}

int rb_entry_destination_copy(const GameState *g, char *buf, size_t buf_len) {
    if (!buf || buf_len == 0) return 0;
    buf[0] = '\0';
    int cid, aidx;
    if (!rb_entry_current_target(g, &cid, &aidx)) return 0;
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    Ability ab;
    memset(&ab, 0, sizeof(ab));
    ab.use_limit = -1;
    if (!rb_decode_card_ability((uint32_t)cid, aidx, &ab)) return 0;
    const char *src = NULL;
    if (!e->effect_started && ab.cost && ab.cost->destination) src = ab.cost->destination;
    else if (ab.effect) src = ab.effect->destination;
    if (src) snprintf(buf, buf_len, "%s", src);
    rb_free_ability(&ab);
    return src ? 1 : 0;
}



/* Mirror abilities.rs:2377-2384 (GameState::entry_trigger_moved_cards):

        self.ability_queue
            .current_entry()
            .and_then(|e| e.trigger_moved_cards.clone())

   That is the ENQUEUE-TIME snapshot carried on the entry — NOT the live
   `recently_moved_cards` ring. The distinction is the whole point of the
   snapshot and every Rust consumer depends on it:

     * condition/card.rs:1703-1711, :1780-1790, :3884-3893 (moved_card_pool)
       and :4375-4381 (preceding_moved) all resolve the event set as
       "this ability's own `moved_cards` -> the enqueue snapshot -> the live
       global", and the snapshot is preferred over the global specifically
       because cross-seat resolutions and the post-`clear_effect_tracking`
       drains have already emptied the global by the time the effect runs.
     * effects/deck.rs:226-234 (`resolve_discard_per_unit_count`) is handed
       `recently_moved_cards.or(entry_trigger_moved_cards)`, i.e. "only cards
       moved by the current cost/effect batch, not the full waitroom".
     * effects/resource.rs:908-927 chains snapshot -> recently_moved ->
       last_cost_moved for `preceding_moved`.
     * condition/state.rs:863-869, :938-942 reads the snapshot as the only
       surviving evidence that THIS card's move caused the trigger.

   The C body ignored `e->trigger_moved_cards` entirely and returned a copy of
   the live `g->recently_moved` ring, so the snapshot the builder writes at
   :1601-1610 was write-only in the whole port: no C reader consumed it. It
   also served the result out of a file-static buffer, which made the accessor
   non-reentrant and aliased across GameStates.

   The snapshot now comes straight off the entry, so the pointer is valid for
   as long as the entry is and no copy is needed. `n_trigger_moved_cards == 0`
   is reported as NULL/0 — RbQueueEntry stores a bare count, not an
   `Option<SmallVec>`, so "the enqueuer passed no batch" and "the enqueuer
   passed an empty batch" are the same value here; every Rust consumer listed
   above falls through to the live global on the empty case anyway, except
   resource.rs:911, where the difference is a zero-card selection. */
const int16_t *rb_entry_trigger_moved_cards(const GameState *g, int *out_count) {
    if (out_count) *out_count = 0;
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return NULL;
    const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
    int n = e->n_trigger_moved_cards;
    if (getenv("RB_TRACE_PENDING"))
        fprintf(stderr, "[SNAP_READ] cur=%d cid=%d n=%d started=%d\n", g->queue.cur,
                e->card_id, n, e->effect_started);
    if (n <= 0) return NULL;
    int cap = (int)(sizeof(e->trigger_moved_cards) / sizeof(e->trigger_moved_cards[0]));
    if (n > cap) n = cap;
    if (out_count) *out_count = n;
    return e->trigger_moved_cards;
}

int rb_entry_snapshot_last_energy_placed_by_effect(const GameState *g) {
    /* Rust reads the entry's snapshot_movements (core/game_state/abilities/mod.rs
       entry_snapshot_last_energy_placed_by_effect); RbQueueEntry carries no
       movement snapshot in the C, so the live batch -- the same predicate
       GameState::last_energy_placed_by_effect derives -- is the representable
       half. The field it used to read had no writer. */
    return rb_batch_has_effect_energy_placement(g);
}

const char *rb_entry_snapshot_last_energy_placed_by_player(const GameState *g) {
    if (!g) return NULL;
    return g->last_energy_placed_by_player ? "self" : NULL;
}

int rb_entry_snapshot_last_area_move_card_id(const GameState *g) {
    if (!g || g->last_area_move_card_id < 0) return -1;
    return g->last_area_move_card_id;
}

const char *rb_entry_snapshot_last_area_move_by_player(const GameState *g) {
    if (!g) return NULL;
    return g->last_area_move_by_player ? "self" : NULL;
}

/* ── Build ability queue entry ──────────────────────────────────────── */

/* Mirror abilities.rs:220-248 (GameState::build_ability_queue_entry).

   The `player_id` arm of Rust's struct literal NORMALISES the long form to the
   canonical short one before the entry is ever seen by the drain:

       player_id: if player_id == "player1" { "p1".to_string() }
                  else if player_id == "player2" { "p2".to_string() }
                  else { player_id }

   The C body copied the string verbatim, so every entry enqueued by a caller
   that passes the long form (the TAS zone scan, queue_zone_abilities) was
   stamped "player1"/"player2" while the owner-scoped drain
   (par_available_for, abilities.rs:1473-1476) matches the SHORT form only.
   Such an entry was enqueued, counted as queued, and then silently dropped by
   `rb_process_pending_auto_abilities` without ever resolving — which is why
   the cross-player movement watchers appeared to "arm" (queue grew to 1) but
   granted nothing. Ported here so the drain can see them. */
static void rb_build_ability_queue_entry(GameState *g, int card_id, int ability_idx,
                                         const char *card_no, const char *player_id,
                                         const char *trigger_type,
                                         const int *trigger_moved_cards, int n_moved,
                                         int triggering_member_id) {
    if (!g || card_id < 0) return;
    int idx = g->queue.n_entries;
    if (idx >= RB_QUEUE_DEPTH) return;
    RbQueueEntry *e = &g->queue.entries[idx];
    memset(e, 0, sizeof(*e));
    e->card_id = card_id;
    e->ability_idx = ability_idx;
    e->completed = 0;
    e->cost_paid = 0;
    e->optional_cost_result = -1;
    e->triggering_member_id = triggering_member_id;
    e->use_limit_recorded = 0;
    e->choice_player_id[0] = '\0';
    /* abilities.rs:249-289 (build_ability_queue_entry) — the entry records
       BOTH the trigger type and the movement batch that armed it, and
       rb_entry_trigger_moved_cards / the "those_cards" batch conditions read
       them back. The C builder took `trigger_type` / `trigger_moved_cards` as
       parameters and then dropped them on the floor: `entry.trigger` was never
       written anywhere in the port, and `trigger_moved_cards` stayed zeroed
       even though the RbQueueEntry has the array (include/rabuka.h:978-979).
       Any watcher whose condition reads the trigger batch therefore saw an
       empty list — including every 「それらのカード」 batch condition. */
    if (trigger_type)
        snprintf(e->trigger, sizeof(e->trigger), "%s", trigger_type);
    e->n_trigger_moved_cards = 0;
    if (trigger_moved_cards && n_moved > 0) {
        int n = n_moved;
        if (n > (int)(sizeof(e->trigger_moved_cards) / sizeof(e->trigger_moved_cards[0])))
            n = (int)(sizeof(e->trigger_moved_cards) / sizeof(e->trigger_moved_cards[0]));
        for (int i = 0; i < n; i++) e->trigger_moved_cards[i] = trigger_moved_cards[i];
        e->n_trigger_moved_cards = n;
    }
    /* trigger.rs:287 -- the appearance batch is snapshotted alongside the
       movement batch: `trigger_appeared_cards: self.recently_appeared_cards
       .clone()`. The live list is cleared after each resolved ability
       (queue.rs:144-162), so the entry is the only place a later effect-time
       condition re-check can still find its own 登場 event. */
    e->n_trigger_appeared_cards = 0;
    {
        int n = g->n_recently_appeared;
        if (n > (int)(sizeof(e->trigger_appeared_cards) /
                      sizeof(e->trigger_appeared_cards[0])))
            n = (int)(sizeof(e->trigger_appeared_cards) /
                      sizeof(e->trigger_appeared_cards[0]));
        for (int i = 0; i < n; i++)
            e->trigger_appeared_cards[i] = g->recently_appeared[i];
        e->n_trigger_appeared_cards = n;
    }
    if (getenv("RB_TRACE_PENDING"))
        fprintf(stderr, "[SNAP_STAMP] entry=%d cid=%d n=%d first=%d na=%d\n", idx, card_id,
                e->n_trigger_moved_cards,
                e->n_trigger_moved_cards > 0 ? e->trigger_moved_cards[0] : -1,
                e->n_trigger_appeared_cards);
    if (player_id) {
        const char *canonical = player_id;
        if (!strcmp(player_id, "player1"))      canonical = "p1";
        else if (!strcmp(player_id, "player2")) canonical = "p2";
        snprintf(e->player_id, sizeof(e->player_id), "%s", canonical);
        if (strcmp(player_id, canonical) != 0)
            fprintf(stderr, "[QUEUE_PID_NORMALIZE] entry=%d card=%d ab=%d '%s' -> '%s'\n",
                    idx, card_id, ability_idx, player_id, canonical);
    }
    g->queue.n_entries++;
}

/* ── Trigger auto ability (string-keyed) ────────────────────────────── */

/* Mirror abilities.rs:1260-1267 --
       let requested_text = ability_id
           .strip_prefix(card_no.as_str())
           .and_then(|suffix| suffix.strip_prefix('_'));
   i.e. the key matches when ability_id is exactly "<card_no>_<full_text>".
   Comparing the suffix directly avoids the fixed-buffer truncation a
   snprintf-built "<card_no>_<full_text>" would suffer for long ability text. */
static int par_ability_id_matches(const char *ability_id, const char *card_no,
                                  const char *full_text)
{
    if (!ability_id || !card_no || !full_text) return 0;
    size_t n = strlen(card_no);
    if (strncmp(ability_id, card_no, n) != 0) return 0;
    if (ability_id[n] != '_') return 0;
    return strcmp(ability_id + n + 1, full_text) == 0;
}

void rb_trigger_auto_ability(GameState *g, const char *ability_id,
                             const char *trigger_type, int player_id,
                             const char *source_card_no,
                             int explicit_card_id,
                             const int *trigger_moved_cards, int n_moved,
                             int triggering_member_id) {
    if (!g || !ability_id) return;
    /* abilities.rs:1074 -- the entire body lives inside
       `if let Some(ref card_no) = source_card_id`. With no source card number
       there is nothing to strip the ability_id prefix from, so Rust enqueues
       nothing at all. Mirror that instead of scanning with an empty card_no. */
    if (!source_card_no) return;
    const char *card_no = source_card_no;
    int cid = explicit_card_id;
    if (cid < 0) {
        /* abilities.rs:1078 -- resolve the instance through the player's zones
           using the SOURCE card number (not a zero index). */
        int no_idx = rb_intern_card_no(card_no);
        if (no_idx < 0) return;
        int found = -1;
        if (rb_find_card_by_number_for_player(g, player_id, no_idx, &found) > 0)
            cid = found;
    }
    if (cid < 0) return;
    const char *pid_str = (player_id == 0) ? "p1" : "p2";
    int nab = rb_card_num_abilities((uint32_t)cid);
    for (int a = 0; a < nab; a++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
        /* abilities.rs:1088-1090 -- the ability must carry the requested
           trigger AND the card must not be invalidated for it. */
        if (!rb_ability_matches_trigger(&ab, trigger_type ? trigger_type : "自動") ||
            rb_ability_is_invalidated(g, cid, trigger_type ? trigger_type : "自動")) {
            rb_free_ability(&ab);
            continue;
        }
        if (par_ability_id_matches(ability_id, card_no, ab.full_text)) {
            /* No rb_record_use here, and no entry marking either. Rust's
               enqueue_printed_ability (abilities.rs:1282-1326) records
               NOTHING: the use is spent at resolution by the very same
               record_ability_use call every other path uses, and
               pca_resolve_entry's use-limit gate sees the use still unspent so
               the entry resolves normally and spends its own use in
               pca_resolve_entry (the Early record, gates.rs:301-310).
               The other five scans in this file used to deviate from that by
               spending at enqueue; they no longer do, so this path is no
               longer the odd one out. Marking an entry here without recording
               a use would suppress the resolution record and make
               「{{ターン1回}}」 silently unenforced through this path. */
            rb_build_ability_queue_entry(g, cid, a, card_no, pid_str,
                                        trigger_type, trigger_moved_cards, n_moved, triggering_member_id);
            rb_free_ability(&ab);
            return;
        }
        rb_free_ability(&ab);
    }
    /* Check gained card abilities (ability_id format: "card_no_gained_{idx}") */
    if (strstr(ability_id, "_gained_") != NULL) {
        int ng = rb_card_num_gained_abilities_internal(g, (uint32_t)cid);
        for (int gidx = 0; gidx < ng; gidx++) {
            const Ability *gab = rb_card_gained_ability_internal(g, (uint32_t)cid, gidx);
            if (!gab) continue;
            /* abilities.rs:1140-1144 -- gained abilities honour both the
               trigger match and the invalidation gate. */
            if (!rb_ability_matches_trigger(gab, trigger_type ? trigger_type : "自動")) continue;
            if (rb_ability_is_invalidated(g, cid, trigger_type ? trigger_type : "自動")) continue;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, expected_id, 1024);
            if (!expected_id) return;
#else
            char expected_id[1024];
#endif
            snprintf(expected_id, 1024, "%s_gained_%d", card_no, gidx);
            if (strcmp(expected_id, ability_id) == 0) {
                /* abilities.rs:1361-1375 (enqueue_gained_ability) routes the
                   matched gained ability through the SAME builder as the
                   printed arm, so the entry carries the owner stamp, the
                   trigger type and the enqueue-time movement batch. The C built
                   a bare struct literal here, so a gained 自動 queued by string
                   key arrived with no trigger, no batch snapshot, and (before
                   the builder fix) no owner — invisible to the drain and to every
                   batch condition. */
                rb_build_ability_queue_entry(g, cid,
                                             RB_GAINED_ABILITY_INDEX_BASE + gidx,
                                             card_no, pid_str, trigger_type,
                                             trigger_moved_cards, n_moved,
                                             triggering_member_id);
                return;
            }
        }
    }
}

/* ── Trigger auto ability by index (numeric) ────────────────────────── */

static const char *rb_trigger_kind_to_token(int kind);

void rb_trigger_auto_ability_by_index(GameState *g, int trigger_type,
                                      int player_id, int explicit_card_id,
                                      int ability_index,
                                      const int *trigger_moved_cards, int n_moved,
                                      int triggering_member_id) {
    if (!g || explicit_card_id < 0) return;
    /* abilities.rs:1206 -- an invalidated card never enqueues. */
    {
        const char *tt = rb_trigger_kind_to_token(trigger_type);
        if (rb_ability_is_invalidated(g, explicit_card_id, tt)) return;
    }
    int nab = rb_card_num_abilities((uint32_t)explicit_card_id);
    if (ability_index < 0 || ability_index >= nab) return;
    Ability ab;
    if (!rb_decode_card_ability((uint32_t)explicit_card_id, ability_index, &ab)) return;
    if (!rb_ability_matches_trigger(&ab, "自動")) { rb_free_ability(&ab); return; }
    rb_free_ability(&ab);
    const char *pid_str = (player_id == 0) ? "p1" : "p2";
    const char *tt_str = rb_trigger_kind_to_token(trigger_type);
    /* Same as the printed arm above: Rust's trigger_auto_ability_by_index_refs
       (abilities.rs:1419-1445) records no use, so neither does this. The entry
       stays unflagged, pca_resolve_entry's :2626 gate sees the use unspent and
       lets it resolve, and :2733 spends it. Adding a mark here would suppress
       that record. */
    rb_build_ability_queue_entry(g, explicit_card_id, ability_index, "", pid_str,
                                tt_str, trigger_moved_cards, n_moved, triggering_member_id);
}

/* ── TAS scan: queue abilities for a zone ───────────────────────────── */

/* W8 helper: the nested `trigger_event` object as a Condition, so the
   discard-location guard can read `trigger_event.location` the way Rust's
   `condition.get_trigger_event().and_then(|t| t.location.as_deref())` does
   (abilities.rs:492-496). `rb_cond_get_str` is RB_TAG_STR-only and cannot see
   through a nested dict, so without this the guard reads a different condition
   than Rust on every node whose location is nested. NULL-safe at every step. */
static const Condition *rb_cond_get_obj(const Condition *c, const char *key) {
    if (!c || !key) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, key)) continue;
        if ((f->v.tag == RB_TAG_OBJVAR || f->v.tag == RB_TAG_OBJECT) && f->v.cond)
            return f->v.cond;
        return NULL;
    }
    return NULL;
}

/* Mirror engine/src/core/card/watch.rs::collect_condition_watch_mask step 1
   (WatchMask::PLACED_IN_SUCCESS_ZONE). For the shipped database the only
   condition with this location is PL!-bp8-021-L's 「このカードが成功ライブ
   カード置き場に置かれたとき…」, classified as the pure-push
   WatchEvent::PlacedInSuccessZone (bits == 1, event_bus.rs:264-265). Pure-push
   bits are excluded from active_event_mask (event_bus.rs:395-397), so the
   generic TAS scan MUST NOT enqueue it; only an explicit
   GameEvent::PlacedInSuccessZone at actual success-zone placement may. */
static int rb_cond_success_zone_pure_push(const Condition *c) {
    if (!c) return 0;
    if (c->variant == RB_COND_COMPOUND) {
        for (int i = 0; i < c->n_fields; i++) {
            if (c->fields[i].v.tag == RB_TAG_OBJVAR && c->fields[i].v.cond &&
                rb_cond_success_zone_pure_push(c->fields[i].v.cond))
                return 1;
        }
        return 0;
    }
    const char *loc = rb_cond_get_str(c, "location");
    if (!loc) loc = rb_cond_get_str(rb_cond_get_obj(c, "trigger_event"), "location");
    return loc && !strcmp(loc, "success_live_card_zone");
}

/* Mirror GameState::dispatch_placed_in_success_zone (event_bus.rs:183-250),
   called from flush_events() at the three GameEvent::PlacedInSuccessZone push
   sites in turn/live/resolution.rs (:1751, :1760, :2014). The condition is
   evaluated with activating_card = cid and moved = [cid]; only abilities whose
   watch_event is PlacedInSuccessZone are eligible. */
int rb_dispatch_placed_in_success_zone(GameState *g, int cid, int pl) {
    if (!g || cid < 0 || pl < 0 || pl > 1) return 0;
    const RbPlayer *P = &g->p[pl];
    int in_success = 0;
    for (int i = 0; i < P->success.n; i++)
        if (P->success.cards[i] == cid) { in_success = 1; break; }
    if (!in_success) {
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[EVENT_BUS] PlacedInSuccessZone cid=%d no longer in success zone — skip\n", cid);
        return 0;
    }
    int nab = rb_card_num_abilities((uint32_t)cid);
    int queued = 0;
    for (int a = 0; a < nab; a++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
        if (!rb_ability_matches_trigger(&ab, "自動") ||
            !ab.effect || !ab.effect->condition ||
            !rb_cond_success_zone_pure_push(ab.effect->condition)) {
            rb_free_ability(&ab);
            continue;
        }
        int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
        if (rb_use_limit_reached(&g->queue, cid, a, limit, g->turn)) {
            rb_free_ability(&ab);
            continue;
        }
        int saved_act = g->activating_card;
        int saved_those = g->n_those_cards;
        int saved_ids[RB_MAX_RECENTLY_MOVED];
        for (int sv = 0; sv < saved_those && sv < RB_MAX_RECENTLY_MOVED; sv++)
            saved_ids[sv] = g->those_cards[sv];
        g->activating_card = cid;
        g->those_cards[0] = cid;
        g->n_those_cards = 1;
        int passes = rb_eval_condition_for_host(g, pl, cid, ab.effect->condition);
        g->activating_card = saved_act;
        g->n_those_cards = saved_those;
        for (int sv = 0; sv < saved_those && sv < RB_MAX_RECENTLY_MOVED; sv++)
            g->those_cards[sv] = saved_ids[sv];
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[EVENT_BUS] PlacedInSuccessZone cid=%d ab=%d pl=%d passes=%d\n",
                    cid, a, pl, passes);
        if (passes) {
            int moved[1] = { cid };
            rb_build_ability_queue_entry(g, cid, a, "", (pl == 0) ? "p1" : "p2",
                                         "自動", moved, 1, -1);
            queued++;
        }
        rb_free_ability(&ab);
    }
    return queued;
}

/* ── DeckRefreshed pure-push event (event_bus.rs:256-391) ────────────────────
   Rust Player::refresh sets deck_refresh_pending_event; collect_pending_player_
   events emits GameEvent::DeckRefreshed{owner_seat}; flush_events dispatches it
   to dispatch_deck_refreshed, which
     (1) seeds the owner's refreshed deck as the recently-moved batch when the
         current batch does not already intersect it (Q355: a refresh is a
         waitroom->deck placement for every card it moved),
     (2) scans the owner's STAGE for 自動 abilities whose watch event is
         DeckRefreshed, or (when the batch was not already set) a discard->deck
         ZoneChange placement watcher, and enqueues them.
   The C had no twin: the generic scans only guard DeckRefreshed watchers OUT
   (game_state_abilities.c queue_zone_abilities), so PL!HS-bp8-001-R's
   「控え室にあるカードがデッキに置かれたとき」 +3 blade never fired on any
   refresh (q339 cluster). */

/* WatchMask bits — core/card/watch.rs:18-41. */
#define RB_WATCH_PLACED           (1u << 0)
#define RB_WATCH_DECK_REFRESHED   (1u << 1)
#define RB_WATCH_ZONE_CHANGE      (1u << 2)
#define RB_WATCH_AREA_MOVED       (1u << 3)
#define RB_WATCH_YELL_REVEALED    (1u << 4)
#define RB_WATCH_BATON_TOUCH      (1u << 5)
#define RB_WATCH_APPEARANCE       (1u << 6)
#define RB_WATCH_ENERGY_PLACED    (1u << 7)
#define RB_WATCH_STATE_CHANGED    (1u << 8)
#define RB_WATCH_ABILITY_RESOLVED (1u << 9)
#define RB_WATCH_LIVE_SUCCESS     (1u << 10)
#define RB_WATCH_STATE_INVARIANT  (1u << 11)

/* trigger_event.event_type (Condition::get_trigger_event().event_type). */
static const char *rb_cond_te_type(const Condition *c) {
    const Condition *te = rb_cond_get_obj(c, "trigger_event");
    return te ? rb_cond_get_str(te, "type") : NULL;
}

/* Condition::get_source(): common "source", else trigger_event.source. */
static const char *rb_cond_source_any(const Condition *c) {
    const char *s = rb_cond_get_str(c, "source");
    if (s && s[0]) return s;
    const Condition *te = rb_cond_get_obj(c, "trigger_event");
    if (te) {
        s = rb_cond_get_str(te, "source");
        if (s && s[0]) return s;
    }
    return NULL;
}

/* Condition::get_destination(): common "destination", else trigger_event one. */
static const char *rb_cond_dest_any(const Condition *c) {
    const char *s = rb_cond_get_str(c, "destination");
    if (s && s[0]) return s;
    const Condition *te = rb_cond_get_obj(c, "trigger_event");
    if (te) {
        s = rb_cond_get_str(te, "destination");
        if (s && s[0]) return s;
    }
    return NULL;
}

/* Condition::get_locations() — raw length (0 when absent). */
static int rb_cond_locations_len(const Condition *c) {
    if (!c) return 0;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, "locations")) continue;
        if (f->v.tag == RB_TAG_ARRAY) return (int)f->v.arr_n;
        if (f->v.tag == RB_TAG_STR && f->v.s && f->v.s[0]) return 1;
        return 0;
    }
    return 0;
}

/* Condition::get_locations()[idx] as a string, NULL when absent. */
static const char *rb_cond_locations_at(const Condition *c, int idx) {
    if (!c || idx < 0) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key || strcmp(f->key, "locations")) continue;
        if (f->v.tag == RB_TAG_ARRAY) {
            if (idx < (int)f->v.arr_n && f->v.arr[idx].tag == RB_TAG_STR)
                return f->v.arr[idx].s;
            return NULL;
        }
        if (f->v.tag == RB_TAG_STR && f->v.s) return idx == 0 ? f->v.s : NULL;
        return NULL;
    }
    return NULL;
}

/* Port of core/card/watch.rs::collect_condition_watch_mask (rules 1-11 in the
   same order, with the same early returns for 1-3 and the compound recursion
   first). */
static unsigned rb_cond_watch_mask(const Condition *cond) {
    if (!cond) return 0;
    unsigned mask = 0;
    if (cond->variant == RB_COND_COMPOUND) {
        for (uint32_t i = 0; i < cond->n_fields; i++) {
            const CondField *f = &cond->fields[i];
            if (!f->key || strcmp(f->key, "conditions")) continue;
            if (f->v.tag == RB_TAG_ARRAY) {
                for (uint32_t j = 0; j < f->v.arr_n; j++)
                    if (f->v.arr[j].tag == RB_TAG_OBJVAR && f->v.arr[j].cond)
                        mask |= rb_cond_watch_mask(f->v.arr[j].cond);
            } else if (f->v.tag == RB_TAG_OBJVAR && f->v.cond) {
                mask |= rb_cond_watch_mask(f->v.cond);
            }
        }
    }
    const char *text = rb_cond_get_str(cond, "text");
    if (text && strstr(text, "能力が解決"))
        return mask | RB_WATCH_ABILITY_RESOLVED;
    const char *loc = rb_cond_get_str(cond, "location");
    const char *mov = rb_cond_get_str(cond, "movement");
    const char *te_type = rb_cond_te_type(cond);
    uint8_t variant = cond->variant;
    /* 1. Placed in success live card zone. */
    if (loc && (!strcmp(loc, "success_live_zone") || !strcmp(loc, "success_live_card_zone")))
        return mask | RB_WATCH_PLACED;
    /* 2. Owner's deck refreshed (LocationCondition + location deck + リフレッシュ). */
    if (variant == RB_COND_LOCATION && loc && !strcmp(loc, "deck") &&
        text && strstr(text, "リフレッシュ"))
        return mask | RB_WATCH_DECK_REFRESHED;
    /* 3. True state-based invariant. */
    if (variant == RB_COND_GROUP &&
        rb_cond_get_bool(cond, "negation", 0) &&
        rb_cond_get_bool(cond, "exclude_self", 0) &&
        loc && !strcmp(loc, "stage"))
        return mask | RB_WATCH_STATE_INVARIANT;
    /* 4. Yell revealed. */
    if (mov && !strcmp(mov, "moves") && loc && !strcmp(loc, "revealed_cards"))
        mask |= RB_WATCH_ZONE_CHANGE;
    else if ((loc && !strcmp(loc, "revealed_cards")) || rb_cond_get_bool(cond, "yell_trigger", 0))
        mask |= RB_WATCH_YELL_REVEALED;
    /* 5. Baton touch. */
    if ((te_type && !strcmp(te_type, "baton_touch")) || (mov && !strcmp(mov, "baton_touch")))
        mask |= RB_WATCH_BATON_TOUCH;
    /* 6. Energy placed. */
    if (te_type && !strcmp(te_type, "energy_placed"))
        mask |= RB_WATCH_ENERGY_PLACED;
    /* 7. Area move. */
    if ((te_type && !strcmp(te_type, "area_move") &&
         !(loc && !strcmp(loc, "revealed_cards"))) ||
        (mov && !strcmp(mov, "position_change")))
        mask |= RB_WATCH_AREA_MOVED;
    /* 8. State change. */
    if (variant == RB_COND_STATE || (te_type && !strcmp(te_type, "state_change")))
        mask |= RB_WATCH_STATE_CHANGED;
    /* 9. Appearance. */
    if (variant == RB_COND_APPEARANCE ||
        (te_type && (!strcmp(te_type, "appearance") || !strcmp(te_type, "temporal_count"))))
        mask |= RB_WATCH_APPEARANCE;
    /* 10. Live success. */
    if ((mov && !strcmp(mov, "live_success")) ||
        (te_type && !strcmp(te_type, "live_success")) ||
        (text && (strstr(text, "ライブが成功") || strstr(text, "ライブに成功"))))
        mask |= RB_WATCH_LIVE_SUCCESS;
    /* 11. Zone change. */
    const char *src = rb_cond_source_any(cond);
    if ((te_type && !strcmp(te_type, "zone_change")) ||
        rb_cond_locations_len(cond) >= 2 ||
        (src && !strcmp(src, "preceding_moved")) ||
        (loc && !strcmp(loc, "live_card_zone") && mov && !strcmp(mov, "moved")) ||
        (loc && !strcmp(loc, "energy_zone") && mov && !strcmp(mov, "moves") &&
         !(te_type && !strcmp(te_type, "energy_placed"))))
        mask |= RB_WATCH_ZONE_CHANGE;
    return mask;
}

/* Rust GameState::cards_moved_this_turn.is_empty() — the C twin is a packed
   bitset (rabuka.h moved_this_turn[]), so emptiness is a scan over the bits. */
static int rb_moved_this_turn_any(const GameState *g) {
    for (size_t i = 0; i < sizeof(g->moved_this_turn); i++)
        if (g->moved_this_turn[i]) return 1;
    return 0;
}

/* Mirror GameState::active_event_mask (event_bus.rs:398-439): the event
   families live for THIS scan. `n_moved` is the scan's batch, captured before
   the pure-push flush exactly as trigger.rs:457-460 does.

   Pure-push bits (PLACED_IN_SUCCESS_ZONE, DECK_REFRESHED) are deliberately
   ABSENT: dispatch_game_event returns WatchMask::EMPTY for both
   (event_bus.rs:154-172), so a pure-push watcher is never armed by the
   generic 自動 scan — only by its own GameEvent dispatch
   (rb_dispatch_placed_in_success_zone / rb_dispatch_deck_refreshed).

   QA Q355 distractor (q355_opponent_refresh_does_not_grant): during P1's
   performance the pending DeckRefreshed of P2 (from P2's draw-phase refresh)
   is flushed; that seeds recently_moved with P2's deck but adds NO mask bit.
   With an empty scan batch ZONE_CHANGE is therefore inactive and 花帆's
   placement watcher is skipped — without this gate the C evaluated the
   condition against the freshly seeded batch and granted 3 blades. */
static unsigned rb_active_event_mask(const GameState *g, int n_moved) {
    unsigned mask = RB_WATCH_STATE_INVARIANT;
    if (n_moved > 0 || g->n_batch_movements > 0) mask |= RB_WATCH_ZONE_CHANGE;
    if (g->yell_occurred || g->re_yell_occurred || g->n_revealed > 0)
        mask |= RB_WATCH_YELL_REVEALED;
    if (g->n_recently_state_changed > 0) mask |= RB_WATCH_STATE_CHANGED;
    if (g->n_recently_appeared > 0 || g->n_cards_appeared_this_turn > 0 ||
        g->debut_count_this_turn[0] > 0 || g->debut_count_this_turn[1] > 0)
        mask |= RB_WATCH_APPEARANCE;
    if (g->baton_touch_replaced_member_id >= 0 ||
        g->baton_touch_arriving_card_id >= 0 ||
        g->baton_touch_count_p1 > 0 || g->baton_touch_count_p2 > 0)
        mask |= RB_WATCH_BATON_TOUCH;
    if (g->n_turn_area_movements > 0 || rb_moved_this_turn_any(g) || n_moved > 0)
        mask |= RB_WATCH_AREA_MOVED;
    if (g->n_batch_movements > 0 || n_moved > 0) mask |= RB_WATCH_ENERGY_PLACED;
    if (g->live_success[0] || g->live_success[1]) mask |= RB_WATCH_LIVE_SUCCESS;
    return mask;
}

/* Compound-child arm of needs_dispatch_prefilter (event_bus.rs:457-471). */
static int rb_cond_child_prefilters(const Condition *ch) {
    if (!ch) return 0;
    if (ch->variant == RB_COND_STATE) return 1;
    if (ch->variant == RB_COND_LOCATION) {
        /* Require an explicit `location` key: pure source/destination
           placement conditions (no `location`, e.g. DIVE! PL!N-bp4-026-L's
           discard->hand child) fail prefilter eval mid-chain in C when an
           inner draw scan has already replaced recently_moved. */
        const char *cl = rb_cond_get_str(ch, "location");
        if (cl && strcmp(cl, "revealed_cards") != 0) return 1;
    }
    const char *mv = rb_cond_get_str(ch, "movement");
    if (mv && (!strcmp(mv, "moved") || !strcmp(mv, "moves") ||
               !strcmp(mv, "position_change") || !strcmp(mv, "baton_touch") ||
               !strcmp(mv, "live_success")))
        return 1;
    return 0;
}

/* Mirror GameState::needs_dispatch_prefilter (event_bus.rs:443-473): during
   the 自動 scan the condition is evaluated with the scan's moved batch and the
   ability is skipped when it fails (scan_cond_skip, :611-639). Covers the
   five event-family masks, the Location (non revealed_cards) shape, and a
   Compound with a State / Location / movement child.

   Without the Compound/AREA_MOVED arm, a compound area-move watcher whose
   condition is FALSE at the scan (e.g. 花帆's/PL!SP-pb2-028-N's 「エリアを
   移動したとき」 while only a deck->discard move happened) was still
   enqueued with passes=0; it later resolved against the post-swap batch and
   fired a second time (area_move stress step1/step3: energy 8 vs 6). */
static int rb_needs_dispatch_prefilter(unsigned wmask, const Condition *cond) {
    if (wmask & (RB_WATCH_AREA_MOVED | RB_WATCH_BATON_TOUCH | RB_WATCH_ENERGY_PLACED |
                 RB_WATCH_STATE_CHANGED | RB_WATCH_LIVE_SUCCESS))
        return 1;
    if (cond && cond->variant == RB_COND_LOCATION) {
        const char *loc = rb_cond_get_str(cond, "location");
        if (!loc || strcmp(loc, "revealed_cards") != 0) return 1;
    }
    if (cond && cond->variant == RB_COND_COMPOUND) {
        for (uint32_t i = 0; i < cond->n_fields; i++) {
            const CondField *f = &cond->fields[i];
            if (!f->key || strcmp(f->key, "conditions")) continue;
            if (f->v.tag == RB_TAG_ARRAY) {
                for (uint32_t j = 0; j < f->v.arr_n; j++) {
                    if (f->v.arr[j].tag != RB_TAG_OBJVAR) continue;
                    if (rb_cond_child_prefilters(f->v.arr[j].cond)) return 1;
                }
            } else if (f->v.tag == RB_TAG_OBJVAR &&
                       rb_cond_child_prefilters(f->v.cond)) {
                return 1;
            }
        }
    }
    return 0;
}

int rb_dispatch_deck_refreshed(GameState *g, int owner_seat) {
    if (!g || (owner_seat != 0 && owner_seat != 1)) return 0;
    RbPlayer *P = &g->p[owner_seat];
    const char *player_id = owner_seat == 0 ? "p1" : "p2";
    int owner_deck[RB_MAX_ZONE];
    int n_deck = P->deck.n;
    if (n_deck > RB_MAX_ZONE) n_deck = RB_MAX_ZONE;
    for (int i = 0; i < n_deck; i++) owner_deck[i] = P->deck.cards[i];
    int batch_already_set = 0;
    for (int i = 0; i < g->n_recently_moved && !batch_already_set; i++) {
        int cid = g->recently_moved[i];
        for (int k = 0; k < n_deck; k++)
            if (owner_deck[k] == cid) { batch_already_set = 1; break; }
    }
    if (!batch_already_set && n_deck > 0) {
        int k = n_deck > RB_MAX_RECENTLY_MOVED ? RB_MAX_RECENTLY_MOVED : n_deck;
        g->n_recently_moved = 0;
        for (int i = 0; i < k; i++) g->recently_moved[g->n_recently_moved++] = owner_deck[i];
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[Q355] DeckRefreshed owner_seat=%d seeding discard->deck batch n=%d\n",
                    owner_seat, g->n_recently_moved);
    }
    int queued = 0;
    for (int slot = 0; slot < RB_STAGE_SIZE; slot++) {
        int cid = P->stage[slot];
        if (cid < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (!rb_ability_matches_trigger(&ab, "自動") ||
                !ab.effect || !ab.effect->condition) {
                rb_free_ability(&ab);
                continue;
            }
            unsigned mask = rb_cond_watch_mask(ab.effect->condition);
            int is_refresh_watcher = (mask == RB_WATCH_DECK_REFRESHED);
            int is_placement_watcher = 0;
            if (!batch_already_set && mask == RB_WATCH_ZONE_CHANGE) {
                const Condition *c = ab.effect->condition;
                const char *from = rb_cond_source_any(c);
                if (!from) from = rb_cond_locations_at(c, 0);
                const char *to = rb_cond_dest_any(c);
                if (!to) to = rb_cond_locations_at(c, 1);
                if (from && !strcmp(from, "discard") && to && !strcmp(to, "deck"))
                    is_placement_watcher = 1;
            }
            if (!is_refresh_watcher && !is_placement_watcher) {
                rb_free_ability(&ab);
                continue;
            }
            if (!rb_check_effect_position(qz_activation_position(ab.effect), slot)) {
                rb_free_ability(&ab);
                continue;
            }
            int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
            if (rb_use_limit_reached(&g->queue, cid, a, limit, g->turn)) {
                rb_free_ability(&ab);
                continue;
            }
            if (is_placement_watcher) {
                int num_key = (cid << 16) | a;
                if (!rb_claim_batch_slot(g, num_key, -1, 0)) {
                    rb_free_ability(&ab);
                    continue;
                }
            }
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr,
                        "[EVENT_BUS] DeckRefreshed owner=%d card=%d ab=%d refresh=%d placement=%d\n",
                        owner_seat, cid, a, is_refresh_watcher, is_placement_watcher);
            if (!rb_ability_is_invalidated(g, cid, "自動")) {
                const int *moved = is_placement_watcher ? owner_deck : NULL;
                int nm = is_placement_watcher ? n_deck : 0;
                rb_build_ability_queue_entry(g, cid, a, "", player_id, "自動", moved, nm, -1);
                queued++;
            }
            rb_free_ability(&ab);
        }
    }
    return queued;
}

/* event_bus.rs:65-76 collect_pending_player_events + the flush dispatch: for
   each seat whose Player::refresh ran since the last flush, prune stale yell
   reveals and dispatch its DeckRefreshed event watchers. Returns enqueued
   entries. */
int rb_collect_pending_player_events(GameState *g) {
    if (!g) return 0;
    int enqueued = 0;
    for (int seat = 0; seat < 2; seat++) {
        if (!rb_deck_refresh_take_pending(seat)) continue;
        rb_prune_yell_reveals_after_deck_refresh(g, seat);
        enqueued += rb_dispatch_deck_refreshed(g, seat);
    }
    return enqueued;
}

static int queue_zone_abilities(GameState *g, int actor, const int16_t *ids, int n,
                                const char *trigger, const int *moved_cards, int n_moved,
                                int position_change, int energy_placed,
                                int check_discard_guard, int is_stage) {
    int queued = 0;
    const char *pid = (actor == 0) ? "player1" : "player2";
    int want_auto = (trigger && !strcmp(trigger, "自動"));
    /* event_bus.rs:583/661 -- dispatch_event_scan only considers 自動
       abilities whose WatchMask intersects active_event_mask; everything else
       is skipped before its condition is ever evaluated. */
    unsigned active_mask = want_auto ? rb_active_event_mask(g, n_moved) : ~0u;
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        if (cid < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            if (want_auto && !(rb_card_ability_flags((uint32_t)cid, a) & RB_ABFLAG_AUTO)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            int cond_failed = 0;
            /* abilities.rs:471-479 -- the stage scan gates every ability on the
               card's activation position ("position" on the effect, e.g. a
               centre-only watcher). `is_stage` mirrors the fact that Rust only
               performs this check in the stage loop (live/moved scans have no
               card position). */
            if (is_stage && ab.effect &&
                !rb_check_effect_position(qz_activation_position(ab.effect), i)) {
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[QZ_POS_REJECT] cid=%d ab=%d pos='%s' slot=%d\n", cid, a,
                            qz_activation_position(ab.effect) ? qz_activation_position(ab.effect) : "-", i);
                rb_free_ability(&ab);
                continue;
            }
            if (getenv("RB_MOVE_DEBUG")) {
                Card qz_card;
                const char *qz_no = rb_decode_card_by_index((uint32_t)cid, &qz_card)
                                    ? rb_card_string(qz_card.card_no_idx) : "?";
                if (qz_card.card_no_idx) rb_free_card(&qz_card);
                fprintf(stderr, "[QZ_CARD] cid=%d no=%s ab=%d trig='%s' want='%s' match=%d\n",
                        cid, qz_no ? qz_no : "?", a, ab.triggers ? ab.triggers : "-", trigger,
                        rb_ability_matches_trigger(&ab, trigger));
            }
            if (!rb_ability_matches_trigger(&ab, trigger) ||
                rb_ability_is_invalidated(g, cid, trigger)) {
                rb_free_ability(&ab);
                continue;
            }
            /* event_bus.rs:661/:737 -- a 自動 ability whose watch family is not
               live in this batch is skipped outright (see rb_active_event_mask). */
            if (want_auto && ab.effect && ab.effect->condition) {
                unsigned wmask = rb_cond_watch_mask(ab.effect->condition);
                if ((wmask & active_mask) == 0) {
                    if (getenv("RB_MOVE_DEBUG"))
                        fprintf(stderr, "[QZ_MASK] cid=%d ab=%d wmask=0x%x active=0x%x skip\n",
                                cid, a, wmask, active_mask);
                    rb_free_ability(&ab);
                    continue;
                }
            }
            if (ab.effect && rb_effect_is_ability_resolution_watcher(ab.effect))
                { rb_free_ability(&ab); continue; }
            if (ab.effect && ab.effect->condition) {
                const char *loc = rb_cond_get_str(ab.effect->condition, "location");
                if (loc && !strcmp(loc, "revealed_cards") && !g->yell_occurred) {
                    rb_free_ability(&ab);
                    continue;
                }
            }
            /* W8. Discard-location guard for stage cards: skip discard-location
               abilities when the card is on stage (not in discard).

               Rust twin, term for term: GameState::is_stale_discard_condition
               (core/game_state/abilities.rs:486-501), called from the AUTO_SCAN
               at abilities.rs:669-678 with in_discard =
               player1.waitroom.cards.contains(&card_id) ||
               player2.waitroom.cards.contains(&card_id).
               RbPlayer::discard IS Rust's waitroom -- rabuka.h:770 labels the
               bag "waitroom" -- so the C's both-seats bag probe is the same test.

               The old C line was missing TWO of Rust's four terms, and it is in
               the trigger scan, so each missing term changes WHICH ABILITY FIRES:

                 (a) Rust returns false IMMEDIATELY when the condition's source
                     is "preceding_moved" (abilities.rs:487). A "preceding moved
                     card is in the waiting room" watcher tracks OTHER cards
                     reaching the discard, not this card being in it -- the doc
                     comment at abilities.rs:482-485 says exactly that. The C had
                     no exemption, so it DROPPED abilities Rust keeps.
                 (b) Rust reads the location as get_location().or_else(|| the
                     nested trigger_event's location).unwrap_or("")
                     (abilities.rs:490-497). The C read only the flat `location`
                     key, so a condition whose discard location lives under
                     trigger_event was missed entirely.
                 (c) Rust's last term is the same disjunction the C had, written
                     with explicit parens. C precedence already grouped it the
                     same way (&& binds tighter than ||), so (c) is a READABILITY
                     fix, not a behaviour change -- and the point of making it
                     explicit is that the next reader cannot silently re-group it.

               Zone::from_str("discard") == Some(Zone::Discard) and the C's
               !strcmp(loc, "discard") are the same test: rb_ability_zone_from_str
               (enums.c) is a 32/32 twin of Zone::from_str (enums.rs:89-122) and
               only the exact literal "discard" maps to Discard ("waitroom" maps to
               its own variant), so no term is gained or lost by keeping strcmp.

               Reachability of (a) and (b) on the shipped bytecode is the
               W-A8-discard row of tools/audit_w_gate.c -- measured, not assumed. */
            /* movement=="baton_touch" is NOT a location requirement: the
               `trigger_event.location: "discard"` on 「このメンバーがステージ
               から控え室に置かれたとき、バトンタッチしていた場合」 marks the
               replaced member, and Rust's evaluate_baton_touch_condition
               (movement.rs:869-1088) never asks whether the ACTIVATING card is
               in the waitroom (only the replaced member, :966-988). The legacy
               Rust polling scanner's `is_stale_discard_condition` this guard
               mirrors has since been removed (trigger.rs:480-483), so applying
               it here dropped every stage member's baton-touch watcher at
               enqueue time (measured: PL!HS-sd1-001-SD's 自動 watcher never
               entered the queue on a baton play, so the Rust trace's
               Rule 9.5.3.2 SelectAutoAbility prompt over it + the arriving
               debut never appeared in C). */
            if (check_discard_guard && ab.effect && ab.effect->condition) {
                const Condition *dc = ab.effect->condition;
                const char *dmv = rb_cond_get_str(dc, "movement");
                if (dmv && !strcmp(dmv, "baton_touch")) {
                    /* not a stale-discard shape — see above */
                } else {
                const char *dloc = rb_cond_get_str(dc, "location");
                if (!dloc) dloc = rb_cond_get_str(rb_cond_get_obj(dc, "trigger_event"), "location");
                const char *dsrc = rb_cond_get_str(dc, "source");
                if (dloc && !strcmp(dloc, "discard") && dsrc && !strcmp(dsrc, "preceding_moved"))
                    dloc = NULL;   /* abilities.rs:487 -- never stale */
                /* trigger.rs (removed is_stale_discard_condition): a TWO-ZONE
                   clause is a placement watcher, not a state check on this
                   card. 「自分の控え室にあるカードがデッキに置かれたとき」
                   (花帆 PL!HS-bp8-001-R ab#1, QA Q339) carries
                   `location: discard` because that is the SOURCE of the move,
                   and `locations: ["discard","deck"]` — the watched card is
                   some OTHER card going discard -> deck, so a member sitting
                   on stage can satisfy it. Reading `location` alone classified
                   it as stale and it never entered the queue at all. */
                if (rb_cond_locations_len(dc) >= 2)
                    dloc = NULL;
                if (dloc && !strcmp(dloc, "discard")) {
                    const char *ct = rb_cond_get_str(dc, "card_type");
                    const char *target = rb_cond_get_str(dc, "target");
                    if ((ct && !strcmp(ct, "member_card")) || (target && !strcmp(target, "self"))) {
                        int in_discard = 0;
                        for (int pl = 0; pl < 2; pl++) {
                            const RbPlayer *P = &g->p[pl];
                            for (int d = 0; d < P->discard.n; d++)
                                if (P->discard.cards[d] == cid) { in_discard = 1; break; }
                            if (in_discard) break;
                        }
                        if (!in_discard) { rb_free_ability(&ab); continue; }
                    }
                }
                } /* end non-baton_touch discard guard */
            }
            if (ab.effect && ab.effect->has_condition && ab.effect->condition
                && rb_condition_is_event_based(ab.effect->condition)) {
                int saved = g->activating_card;
                g->activating_card = cid;
                /* NOTE: exposing the trigger's moved batch here was measured
                   NET ZERO (recover_live +4, mill -4) and reverted. */
                /* host_cid is the scanned card: Rust's ConditionContext carries
                   activating_card_id = the watcher (event_bus.rs scan_cond_skip
                   :615-619 sets it before evaluating), and the appearance
                   self-guard (condition.c eval_appearance_stage) rejects when
                   the host is unresolvable. Passing -1 dropped every
                   appearance leg of an OR watcher at enqueue time. */
                /* event_bus.rs:617 evaluates the enqueue-time condition with
                   `ConditionContext::with_moved_cards(self, moved_cards)` --
                   the batch that caused THIS event. The C evaluated against the
                   bare global pool, so a condition whose subject is the moved
                   batch (Like a Treasure ab#1: a 虹ヶ咲 live moved deck->discard)
                   saw nothing and never offered its optional (recover_live m).
                   Published through those_cards, which is resolve_moved_cards_
                   source's first leg, and restored afterwards so an outer
                   resolution's relay is untouched. */
                int saved_those = g->n_those_cards;
                int saved_ids[RB_MAX_RECENTLY_MOVED];
                for (int sv = 0; sv < saved_those && sv < RB_MAX_RECENTLY_MOVED; sv++)
                    saved_ids[sv] = g->those_cards[sv];
                if (moved_cards && n_moved > 0) {
                    int nn = n_moved > RB_MAX_RECENTLY_MOVED ? RB_MAX_RECENTLY_MOVED : n_moved;
                    for (int mv = 0; mv < nn; mv++) g->those_cards[mv] = moved_cards[mv];
                    g->n_those_cards = nn;
                }
                if (getenv("RB_MOVE_DEBUG")) {
                    fprintf(stderr, "[QZ_THOSE] cid=%d n_moved=%d moved:", cid, n_moved);
                    for (int mv = 0; mv < n_moved && mv < 8; mv++) fprintf(stderr, " %d", moved_cards ? moved_cards[mv] : -999);
                    fprintf(stderr, " those=%d\n", g->n_those_cards);
                }
                int passes = rb_eval_condition_for_host(g, actor, cid, ab.effect->condition);
                cond_failed = !passes;
                g->n_those_cards = saved_those;
                for (int sv = 0; sv < saved_those && sv < RB_MAX_RECENTLY_MOVED; sv++)
                    g->those_cards[sv] = saved_ids[sv];
                g->activating_card = saved;
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[QZ_COND] cid=%d ab=%d passes=%d pending=%d state=%d cur=%d\n",
                            cid, a, passes, g->queue.has_pending, g->queue.state, g->queue.cur);
                /* Rust dispatch_event_scan's condition prefilter (event_bus.rs
                   scan_cond_skip, :611-639) SKIPS the ability when the
                   prefiltered condition fails -- for every ability, not only
                   conditional_on_optional ones. The old body had the
                   `!passes` test nested under that action test (dangling if),
                   so a failed event condition still enqueued the watcher and it
                   over-fired on any later board state.
                   EXCEPTION while a choice is pending: Rust's process loop runs
                   only while no choice is pending (ability/queue.rs:172), so it
                   never evaluates a trigger in the middle of an answered
                   sub-resolution. The C's nested drain does, with the event
                   half-complete; vetoing on that early, incomplete evaluation
                   dropped watchers Rust would enqueue after the answer. */
                /* Rust's prefilter (event_bus.rs scan_cond_skip :611-639) skips
                   ANY ability whose event condition fails. Enforcing that here
                   for every variant regressed parity_jidou (an ability that
                   resolves correctly after its event completes was dropped at
                   the enqueue-time evaluation), so the guard is scoped to the
                   pure MOVEMENT shape, whose evaluation reads the movement
                   batch directly and is the one this port can answer
                   faithfully at enqueue time.

                   The guard is NOT lifted while a choice is pending. Rust's
                   process loop runs only while no choice is pending
                   (ability/queue.rs:172), so a mid-answer scan is a C-only
                   extra; keeping a failed MOVEMENT watcher from it cannot lose
                   anything Rust enqueues, because the post-answer scan sees the
                   COMPLETE batch and enqueues it there. Keeping it was measured
                   to double-fire: parity_jidou_watch2 E3 enqueued すみれ on the
                   half-complete batch (passes=0, pending=1), the swap then made
                   her execution-time condition true, and the post-swap scan
                   enqueued her again -- draw + heart02 twice. */
                /* Rust's needs_dispatch_prefilter (event_bus.rs:443-472)
                   evaluates the condition at scan time for STATE_CHANGED
                   watchers too, not only AREA_MOVED. When it fails the scan
                   returns before claim_scan_tail, so the batch key is NOT
                   claimed and the later state-change scan can still enqueue
                   the ability. The C skipped only RB_COND_MOVEMENT, so a
                   state-change watcher (e.g. Maki ab#1, cost<=4 opponent
                   waited by an own effect) claimed its key on the swap's
                   movement scan while the transition had not happened yet,
                   and the real state-change scan then saw dup=1 and dropped
                   the draw (parity_jidou_state B_real_swap...). */
                int prefilter = rb_needs_dispatch_prefilter(
                    rb_cond_watch_mask(ab.effect->condition),
                    ab.effect->condition);
                if (!passes && prefilter) {
                    rb_free_ability(&ab);
                    continue;
                }
                /* event_bus.rs:161-168 (collect_condition_watch_mask item 2):
                   a 「自分のデッキがリフレッシュしたとき」 watcher subscribes to
                   WatchMask::DECK_REFRESHED, a PURE-PUSH event (event_bus.rs:18,
                   :121-123 is_event_driven). It can therefore never be armed by
                   an ordinary area-move scan. The C scan carries no watch mask;
                   this shape is decidable from the decoded condition alone
                   (LocationCondition + location "deck" + text リフレッシュ), so
                   it is guarded exactly. Without it the optional mill's own
                   deck->waitroom move enqueued ミア's DRAW 2 / DISCARD 1 too. */
                if (ab.effect->condition->variant == RB_COND_LOCATION) {
                    const char *dkloc = rb_cond_get_str(ab.effect->condition, "location");
                    const char *dktext = rb_cond_get_str(ab.effect->condition, "text");
                    if (dkloc && !strcmp(dkloc, "deck") && dktext &&
                        strstr(dktext, "\xE3\x83\xAA\xE3\x83\x95\xE3\x83\xAC\xE3\x83\x83\xE3\x82\xB7\xE3\x83\xA5") &&
                        !g->p[actor].deck_refreshed_this_turn) {
                        rb_free_ability(&ab);
                        continue;
                    }
                }
                /* event_bus.rs:183-250 + :395-397 — a success_live_card_zone
                   condition is a PURE-PUSH PlacedInSuccessZone watcher, absent
                   from active_event_mask. Without this guard the live-zone scan
                   at phases.rs:1050 enqueued 奇跡 while the card was still in
                   the live zone (success count 0), raising its look-4 prompt
                   before the live verdict existed (Q330: 4 traces). */
                if (rb_cond_success_zone_pure_push(ab.effect->condition)) {
                    rb_free_ability(&ab);
                    continue;
                }
                /* Heuristic guard: each_time + energy_zone comparison */
                if (ab.effect->n_extra > 0) {
                    const char *tt = NULL;
                    for (int k = 0; k < ab.effect->n_extra; k++)
                        if (ab.effect->extra_k[k] && !strcmp(ab.effect->extra_k[k], "trigger_type"))
                            tt = ab.effect->extra_v[k];
                    if (tt && !strcmp(tt, "each_time")) {
                        const char *loc = rb_cond_get_str(ab.effect->condition, "location");
                        if (loc && !strcmp(loc, "energy_zone") && !energy_placed)
                            { rb_free_ability(&ab); continue; }
                    }
                }
            }
            /* Movement gate: "moved" self_target + single-location requires card in
               moved_cards (abilities.rs:612-622). `self_target` is a wire BOOLEAN,
               not a string, so it must be read as one. */
            if (ab.effect && ab.effect->condition) {
                const char *mov = rb_cond_get_str(ab.effect->condition, "movement");
                if (mov && !strcmp(mov, "moved") &&
                    rb_cond_get_bool(ab.effect->condition, "self_target", 0)) {
                    int in_batch = 0;
                    for (int m = 0; m < n_moved; m++)
                        if (moved_cards && moved_cards[m] == cid) { in_batch = 1; break; }
                    if (!in_batch) { rb_free_ability(&ab); continue; }
                }
            }
            /* abilities.rs:728-744 (hooked_by_foreign_cause) — a marker-
               carrying AREA-MOVE watcher whose last area move was caused by
               the other player belongs to the push_movement_event hook; the
               generic scan must not enqueue it a second time. Stage cards
               only, matching the Rust loop the guard lives in. */
            if (is_stage && rb_hooked_by_foreign_cause(g, ab.effect, cid, actor)) {
                rb_free_ability(&ab);
                continue;
            }
            int key = rb_queue_key(cid, a);
            int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
            /* abilities.rs:582-584 -- key AND batch, not key alone. */
            if (key == g->just_completed_ability_key &&
                rb_just_completed_batch_matches(g, moved_cards, n_moved))
                { rb_free_ability(&ab); continue; }
            if (rb_use_limit_reached(&g->queue, cid, a, limit, g->turn)) { rb_free_ability(&ab); continue; }
            int dup = rb_batch_key_seen(g, key);
            /* abilities.rs:594-598 + :676-678 -- §9.7.2.1: a `preceding_moved`
               card_count condition creates one standby entry PER matching moved
               card; every other shape creates a single entry. */
            int mult = ab.effect
                ? rb_trigger_instance_count(moved_cards, n_moved, ab.effect, g)
                : 1;
            if (mult < 0) mult = 0;
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[QZ_TAIL] cid=%d ab=%d key=%d dup=%d just_done=%d limit=%d mult=%d pending=%d\n",
                        cid, a, key, dup, key == g->just_completed_ability_key, limit,
                        mult, g->queue.has_pending);
            /* A zero-multiplicity claim is not a fired trigger. Rust claims the
               key in claim_scan_tail only after its condition prefilter
               (event_bus.rs:697-703) let the ability through with the COMPLETE
               event batch; the C's nested drain scans while a choice is still
               open, so `moved_cards` can be empty and multiplicity 0. Recording
               that key would veto the real post-answer scan of the same batch
               (parity_trigger_paths hs_pb1_003: the per-discard watcher was
               scanned before the discard with mult=0, its key spent, and the
               scan after the move saw dup=1). Enqueue nothing, claim nothing. */
            if (!dup && (mult > 0 || !g->queue.has_pending)) {
                /* NOT an admission gate: an unremembered key still enqueues, as
                   Rust's SmallVec push does. See rb_batch_key_record. */
                rb_batch_key_record(g, key);
                for (int rep = 0; rep < mult; rep++) {
                    if (g->queue.n_entries >= RB_QUEUE_DEPTH) break;
                    if (getenv("RB_TRACE_PENDING"))
                        fprintf(stderr, "[QZ_ENQ] cid=%d ab=%d moved=%p n_moved=%d first=%d\n",
                                cid, a, (const void *)moved_cards, n_moved,
                                (moved_cards && n_moved > 0) ? moved_cards[0] : -1);
                    rb_build_ability_queue_entry(g, cid, a, "", pid, trigger,
                                                moved_cards, n_moved, -1);
                    if (g->queue.n_entries > 0 && cond_failed)
                        g->queue.entries[g->queue.n_entries - 1].cond_failed_at_enqueue = 1;
                    queued++;
                }
                /* MIGRATED (site 2 of 5) — see the note on rb_queue_yell_ability
                   for why the record and the flag have to leave together, and
                   where the use is now spent instead. */
            }
            rb_free_ability(&ab);
        }
    }
    return queued;
}

/* ── TAS scan: recently-moved cards ─────────────────────────────────── */

static int queue_moved_cards_abilities(GameState *g, const int *moved_cards, int n_moved,
                                       const char *trigger, const char *player_id_clone,
                                       int position_change, int energy_placed) {
    int queued = 0;
    for (int i = 0; i < n_moved; i++) {
        int moved_card_id = moved_cards[i];
        if (moved_card_id < 0) continue;
        /* Mirror abilities.rs: the moved_cards list is the trigger-context snapshot
            (recently_moved_cards / those_cards). Cards already on a stage or in a
            live zone are skipped here (scanned separately by queue_zone_abilities)
            so they aren't double-queued; batch_triggered_keys dedups the rest. */
        if (g->p[0].stage[0] == moved_card_id || g->p[0].stage[1] == moved_card_id ||
            g->p[0].stage[2] == moved_card_id || g->p[0].live.cards[0] == moved_card_id ||
            g->p[0].live.cards[1] == moved_card_id || g->p[0].live.cards[2] == moved_card_id ||
            g->p[1].stage[0] == moved_card_id || g->p[1].stage[1] == moved_card_id ||
            g->p[1].stage[2] == moved_card_id || g->p[1].live.cards[0] == moved_card_id ||
            g->p[1].live.cards[1] == moved_card_id || g->p[1].live.cards[2] == moved_card_id)
            continue;
        int nab = rb_card_num_abilities((uint32_t)moved_card_id);
        for (int a = 0; a < nab; a++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)moved_card_id, a, &ab)) continue;
            if (!rb_ability_matches_trigger(&ab, trigger) ||
                rb_ability_is_invalidated(g, moved_card_id, trigger)) {
                rb_free_ability(&ab);
                continue;
            }
            if (ab.effect && rb_effect_is_ability_resolution_watcher(ab.effect))
                { rb_free_ability(&ab); continue; }
            /* event_bus.rs:395-397 — PURE_PUSH bits (PlacedInSuccessZone,
               DeckRefreshed) are excluded from active_event_mask, so a moved-
               cards scan can never enqueue them. Without this, milling
               PL!-bp8-021-L from deck to discard armed its look-4 prompt
               (nozomi_mills_exactly_four_and_gains_a_blade_for_a_muse_live). */
            if (ab.effect && rb_cond_success_zone_pure_push(ab.effect->condition))
                { rb_free_ability(&ab); continue; }
            if (ab.effect && ab.effect->has_condition && ab.effect->condition) {
                if (ab.effect->condition->variant == RB_COND_APPEARANCE)
                    { rb_free_ability(&ab); continue; }
                int saved = g->activating_card;
                g->activating_card = moved_card_id;
                int passes = rb_eval_condition(g, rb_owner_of_card(g, moved_card_id), ab.effect->condition);
                g->activating_card = saved;
                if (!passes) { rb_free_ability(&ab); continue; }
            }
            int key = rb_queue_key(moved_card_id, a);
            /* abilities.rs:582-584 -- key AND batch. A re-scan showing a
               DIFFERENT non-empty batch is a fresh event and must re-fire; the
               bare key equality this replaced swallowed every second event of a
               turn (abilities.rs:255-259). */
            if (key == g->just_completed_ability_key &&
                rb_just_completed_batch_matches(g, moved_cards, n_moved))
                { rb_free_ability(&ab); continue; }
            int dup = rb_batch_key_seen(g, key);
            if (!dup) {
                rb_batch_key_record(g, key);
                rb_build_ability_queue_entry(g, moved_card_id, a, "", player_id_clone,
                                            trigger, moved_cards, n_moved, -1);
                /* MIGRATED (site 3 of 5) — see the note on rb_queue_yell_ability
                   for why the record and the flag have to leave together, and
                   where the use is now spent instead. */
                queued++;
            }
            rb_free_ability(&ab);
        }
    }
    return queued;
}

/* ── Opponent-cause watchers ──────────────────────────────────────────
   Rust twin: engine/src/core/game_state/abilities.rs:1080-1184
   (fire_opponent_cause_watchers_for_move), armed from GameState::push_movement_event
   (core/game_state/modifiers.rs:1888-1930, sequence bump at :1905) for every
   stage→stage area move whose cause player differs from the moved card's owner.
   ⛔ The previous text cited "abilities.rs:1033-1149" and "modifiers.rs:1538-1551";
   both were stale — the function is at :1086 and the movement-event arm at
   modifiers.rs:1888-1930. The body was right; the citations pointed a re-deriver
   at the wrong function. */

/* 「(対戦相手のカードの効果でも発動する。)」 marker.
   Rust: AbilityEffect::fires_on_opponent_effects (card.rs:1419-1421) reads the
   parser-stamped flag off THE EFFECT and nothing else:
       self.fires_on_opponent_effects.unwrap_or(false)
   Rust has no card-level predicate anywhere -- there is no
   `card_fires_on_opponent_effects` in engine/src at all -- and its only two
   consumers (abilities.rs:544 and :1132) both ask the effect they are holding.
   This function used to fall back to src/core/card.c's card-level scan when the
   effect carried no key, which armed every OTHER ability of the same card. The
   fallback was measured over the shipped corpus by walking all 2,639 cards /
   4,925 decoded effects: 10 effects carry the flag, 12 cards answer the
   card-level scan, and 2 (card, ability) pairs -- card 2610 ability 1 and card
   2611 ability 1 -- are armed ONLY by the fallback. Both are gone.
   `card_id` is kept only because the two call sites pass it; the predicate does
   not read it. */
static int rb_effect_fires_on_opponent_effects(const AbilityEffect *e, int card_id) {
    (void)card_id;
    if (e) {
        for (int k = 0; k < e->n_extra; k++)
            if (e->extra_k[k] && !strcmp(e->extra_k[k], "fires_on_opponent_effects"))
                return e->extra_v[k] && !strcmp(e->extra_v[k], "true");
    }
    return 0;
}

/* ── Opponent-cause dedupe identity (abilities.rs:1070-1078, :1151-1168) ──
   Rust keeps the fired identities in `GameState.mods.opp_cause_fired_keys`
   (a HashSet<u64>), cleared with the rest of the turn-scoped movement data by
   clear_card_movement_tracking (modifiers.rs:2041), and TESTED at abilities.rs:1159
   — `if self.mods.opp_cause_fired_keys.contains(&ekey) { continue; }` is the live
   gate, pushed at :1162. So the field is NOT write-only and the C twin is worth
   having.

   ⛔ CORRECTION 2026-10-04 (field census). The previous text here said "C has no
   field for the set, and include/rabuka.h is owned by another agent, so the set
   lives here as a per-(GameState, turn) side table." The first half is FALSE:
   `uint64_t opp_cause_fired_keys[16]` + `n_opp_cause_fired_keys` are declared in
   include/rabuka.h (the RbMods block) and the CLEAR is already landed —
   rb_clear_card_movement_tracking sets `g->mods.n_opp_cause_fired_keys = 0`
   (src/core/modifiers.c, the fold of modifiers.rs:2041). The second half is true
   only in the sense that the field is never WRITTEN.

   ⛔ BLOCKED-ON: src/turn/phase.c:420 — and this is the whole blocker, and it is a
   real, provable divergence rather than a formality. `g->turn++` happens at exactly
   one place in the tree, phase.c:382 (the RB_PHASE_VICTORY rollover); engine.c's
   rb_end_turn rollover was folded into it. That site calls
   rb_clear_card_appearance_tracking(g), which does NOT touch
   `n_opp_cause_fired_keys` — so migrating this side table onto the field would
   leave the set alive across the rollover. The side table avoids that by keying
   every entry on (GameState*, g->turn), and `s_movement_seq` below restarts its
   per-move counter each turn, so migrating WITHOUT the clear produces a hard
   suppression: the same watcher + same moved card on turn N+1 recomputes the same
   ekey (seq restarts at 1) and `contains` returns true, so a
   「(対戦相手のカードの効果でも発動する。)」 watcher that Rust fires on turn N+1 is
   silently dropped for the rest of the game. Exact change: in phase.c's rollover,
   beside the hand-rolled `g->debut_count_this_turn[0]=g->debut_count_this_turn[1]=0;`
   and `g->position_change_occurred_this_turn=0;`, add
   `g->mods.n_opp_cause_fired_keys = 0;` — or replace the whole hand-rolled fold with
   rb_clear_card_movement_tracking(g), which is the exact Rust line (phases.rs:309)
   but needs a prototype in include/rabuka.h that it does not have. Once that lands,
   delete `s_opp_cause_fired[]`, `s_n_opp_cause_fired`, `RB_OPP_CAUSE_FIRED_CAP` and
   RbOppCauseFired, and re-key the two helpers below on
   g->mods.opp_cause_fired_keys[0 .. n_opp_cause_fired_keys]; the turn prune and the
   FIFO reclaim both become unnecessary because the clear is now the lifetime. A
   parity test for the dedupe itself (a re-scan of ONE move must not re-arm, a
   SECOND distinct move of the same card in the same turn must) does not exist:
   tests/test_parity_foreign_cause.c covers the hook and the hooked_by_foreign_cause
   guard, not this set. BLOCKED-ON: tests/ — claim needed for that test.
   The 16-slot field vs Rust's spilling SmallVec is a capacity difference, not a
   semantic one, and is adequate for the corpus. */
#if defined(RB_PROFILE_TIGHT)
/* Single-GameState console profile: stale-turn entries are reclaimed on full
   before any current-turn FIFO drop (see rb_opp_cause_fired_add). */
#define RB_OPP_CAUSE_FIRED_CAP 64
#else
#define RB_OPP_CAUSE_FIRED_CAP 512
#endif
typedef struct { const GameState *g; int turn; uint64_t key; } RbOppCauseFired;
static RbOppCauseFired s_opp_cause_fired[RB_OPP_CAUSE_FIRED_CAP];
static int s_n_opp_cause_fired;

static int rb_opp_cause_fired_contains(const GameState *g, uint64_t key) {
    if (!g) return 0;
    for (int i = 0; i < s_n_opp_cause_fired; i++)
        if (s_opp_cause_fired[i].g == g && s_opp_cause_fired[i].turn == g->turn &&
            s_opp_cause_fired[i].key == key)
            return 1;
    return 0;
}

static void rb_opp_cause_fired_add(const GameState *g, uint64_t key) {
    if (!g || rb_opp_cause_fired_contains(g, key)) return;
    if (s_n_opp_cause_fired >= RB_OPP_CAUSE_FIRED_CAP) {
        /* Reclaim everything that is neither this game nor this turn. If the
           table is still full, this game alone owns it and the turn has been
           running a very long time: drop the oldest identity (FIFO). */
        int w = 0;
        for (int i = 0; i < s_n_opp_cause_fired; i++)
            if (s_opp_cause_fired[i].g == g && s_opp_cause_fired[i].turn == g->turn)
                s_opp_cause_fired[w++] = s_opp_cause_fired[i];
        s_n_opp_cause_fired = w;
        if (s_n_opp_cause_fired >= RB_OPP_CAUSE_FIRED_CAP) {
            memmove(&s_opp_cause_fired[0], &s_opp_cause_fired[1],
                    (RB_OPP_CAUSE_FIRED_CAP - 1) * sizeof(s_opp_cause_fired[0]));
            s_n_opp_cause_fired = RB_OPP_CAUSE_FIRED_CAP - 1;
        }
    }
    s_opp_cause_fired[s_n_opp_cause_fired].g = g;
    s_opp_cause_fired[s_n_opp_cause_fired].turn = g->turn;
    s_opp_cause_fired[s_n_opp_cause_fired].key = key;
    s_n_opp_cause_fired++;
}

/* movement_event_counter mirror (core/game_state/modifiers.rs:1905, field declared
   at core/game_state/mod.rs:257): a monotonically increasing per-movement sequence
   number, part of the dedupe identity so the SAME watcher arms once PER MOVE —
   two distinct moves of the same card within one turn each get their own key,
   while a re-scan of one move does not re-arm. Scoped per (game, turn), which is
   the granularity the fired-key set itself is cleared at.
   ⚠ SAME SHAPE AS `s_opp_cause_fired[]` ABOVE, and it is the one that CAN be
   migrated safely: Rust's `movement_event_counter` is a plain GameState u16 that is
   only ever incremented, never cleared (modifiers.rs:1905), so putting it on `g->`
   needs no rollover hook at all. This file uses the side table only because it
   predates the field. Deleting it is a separate, independent change from the
   `opp_cause_fired_keys` migration above and must not be bundled with it, because
   that one still needs src/turn/phase.c:420. NOT DONE HERE: it is not one of this
   cluster's fields and a dedupe-identity change wants its own test. */
#define RB_MOVEMENT_SEQ_SLOTS 8
typedef struct { const GameState *g; int turn; uint32_t seq; } RbMovementSeq;
static RbMovementSeq s_movement_seq[RB_MOVEMENT_SEQ_SLOTS];
static int s_n_movement_seq;

static uint16_t rb_movement_event_next_seq(const GameState *g) {
    int slot = -1, dead = -1;
    for (int i = 0; i < s_n_movement_seq; i++) {
        if (s_movement_seq[i].g == g && s_movement_seq[i].turn == g->turn) { slot = i; break; }
        if (dead < 0 && s_movement_seq[i].g != g) dead = i;
    }
    if (slot < 0) {
        if (s_n_movement_seq < RB_MOVEMENT_SEQ_SLOTS) {
            slot = s_n_movement_seq++;
        } else if (dead >= 0) {
            slot = dead;
        } else {
            slot = 0; /* every slot is this game: reuse (value only feeds a hash) */
        }
        s_movement_seq[slot].g = g;
        s_movement_seq[slot].turn = g->turn;
        s_movement_seq[slot].seq = 0;
    }
    return (uint16_t)(++s_movement_seq[slot].seq);
}

void rb_fire_opponent_cause_watchers_for_move(GameState *g, int moved_card_id,
                                              int causer_player) {
    if (!g || moved_card_id < 0) return;
    /* abilities.rs:1091-1100 -- the watcher belongs to the MOVED CARD's owner.
       A cause by that same owner is already covered by the owner-side TAS
       scan, so the hook stays silent. */
    int owner = rb_owner_of_card(g, moved_card_id);
    if (owner < 0 || owner == causer_player) return;

    uint16_t seq = rb_movement_event_next_seq(g);

    /* abilities.rs:1101-1106 -- scan the OWNER's stage. */
    const RbPlayer *op = &g->p[owner];
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int watcher_id = op->stage[s];
        if (watcher_id < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)watcher_id);
        for (int a = 0; a < nab; a++) {
            if (!(rb_card_ability_flags((uint32_t)watcher_id, a) & RB_ABFLAG_AUTO)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)watcher_id, a, &ab)) continue;
            /* abilities.rs:1120-1125 -- 自動 only. */
            if (!rb_ability_matches_trigger(&ab, "自動")) { rb_free_ability(&ab); continue; }
            if (!ab.effect) { rb_free_ability(&ab); continue; }
            /* abilities.rs:1130-1134 -- only effects carrying the explicit
               「(対戦相手のカードの効果でも発動する。)」 parenthetical. */
            if (!rb_effect_fires_on_opponent_effects(ab.effect, watcher_id)) {
                rb_free_ability(&ab); continue;
            }
            if (!ab.effect->condition) { rb_free_ability(&ab); continue; }
            /* abilities.rs:1135-1150 -- evaluate the condition under the
               watcher as the activating card and with a moved-card context of
               EXACTLY [moved_card_id] (ConditionContext::with_moved_cards).
               The C condition evaluator reads its moved-card context straight
               out of g->recently_moved, so the context is narrowed here and
               restored afterwards rather than leaking the wider batch. */
            int saved_n_recent = g->n_recently_moved;
            int saved_recent[RB_MAX_RECENTLY_MOVED];
            memcpy(saved_recent, g->recently_moved,
                   sizeof(int) * (size_t)saved_n_recent);
            g->recently_moved[0] = moved_card_id;
            g->n_recently_moved = 1;
            int passes = rb_eval_condition_for_host(g, owner, watcher_id,
                                                    ab.effect->condition);
            memcpy(g->recently_moved, saved_recent,
                   sizeof(int) * (size_t)saved_n_recent);
            g->n_recently_moved = saved_n_recent;
            if (!passes) { rb_free_ability(&ab); continue; }
            /* abilities.rs:1151-1168 -- per-MOVE dedupe identity, then claim
               the plain batch key so an empty-batch rescan pass (which
               bypasses movement gating for composites) cannot re-fire this
               watcher after the hook already did. */
            int num_key = rb_queue_key(watcher_id, a);
            uint64_t ekey = rb_opp_cause_key((uint32_t)num_key, moved_card_id, seq);
            if (rb_opp_cause_fired_contains(g, ekey)) { rb_free_ability(&ab); continue; }
            rb_opp_cause_fired_add(g, ekey);
            /* abilities.rs:1163-1168 ADDS the plain batch key; it does not
               TEST it. The only gate on this arm is opp_cause_fired_keys, which
               is keyed by (ability, moved card, movement sequence) — so a SECOND
               distinct move of the same card in the same turn is a different
               key and must arm again. Treating a pre-existing batch key as a
               skip suppressed that second arming. Duplicate suppression
               against the generic scan is the scan's own claim_batch_slot plus
               rb_hooked_by_foreign_cause, not this side. */
            int already_claimed = rb_batch_key_seen(g, num_key);
            {
                if (!already_claimed) {
                    /* abilities.rs:1163-1168 ADDS the plain batch key. Not an
                       admission gate — see rb_batch_key_record. */
                    rb_batch_key_record(g, num_key);
                }
                /* abilities.rs:1175-1183 — the enqueue carries the move as
                   the watcher's trigger batch. */
                rb_build_ability_queue_entry(g, watcher_id, a, "",
                                            (owner == 0) ? "p1" : "p2", "自動",
                                            &moved_card_id, 1, -1);
                /* MIGRATED (site 4 of 5) — see the note on rb_queue_yell_ability
                   for why the record and the flag have to leave together, and
                   where the use is now spent instead. */
            }
            rb_free_ability(&ab);
        }
    }
}

/* ── Hook-ownership guard for the generic TAS scan ────────────────────
   Rust: GameState::hooked_by_foreign_cause (abilities.rs:506-545), consulted
   from the STAGE loop of trigger_auto_abilities_for_player_with_event
   (abilities.rs:728-744) just before claim_batch_slot.

   A 「対戦相手のカードの効果でも発動する。」 watcher on an AREA MOVE is armed by
   the push_movement_event hook and ONLY when the move was caused by the other
   player. If the generic scan enqueued it as well, a foreign-caused area move
   would fire the watcher twice (once per identity) and — worse — an
   own-caused move could be attributed to the hook. The guard therefore looks
   at the watcher's OWN last area-move record, which is stable across rescan
   passes unlike the per-batch key set.

   Rust reads `turn_area_movements` (abilities.rs:549). That vector exists in
   the C (rabuka.h:1535-1536) and has a real writer —
   rb_record_area_movement in src/core/modifiers.c:803-808 pushes the same
   RbBatchMovement the hook was handed — so this reader reads it directly.

   The batch_movements scan this replaced was wrong twice over: `batch_movements`
   is the PER-BATCH set, which is emptied when the batch closes, so a rescan
   pass after the batch found nothing and the guard silently never fired; and it
   had to reconstruct "was this an AREA move" with a
   source_zone==STAGE && dest_zone==STAGE test that Rust never performs, because
   turn_area_movements only ever holds area moves by construction. The stale
   "C has no such vector" note above this function was false from A8 onward.

   PARITY TEST: tests/test_parity_foreign_cause.c. It pins the vector (a
   foreign-caused area move still answers after the BATCH is closed, which is
   exactly what the old batch_movements scan could not do), the
   `cause_player_id == player` negative, the `.rev().find()` LAST-match
   direction, and the `fires_on_opponent_effects` pre-gate. It deliberately does
   NOT assert a source-unconditional / target-guarded split: the comment in
   modifiers.rs about an unguarded source slot and a guarded target slot belongs
   to record_stage_position_swap, a different function, and this arm has no such
   split -- it matches moved_card_id alone, for any card in the area log. */
int rb_hooked_by_foreign_cause(const GameState *g, const AbilityEffect *e,
                               int card_id, int player) {
    if (!g || !e || !rb_effect_fires_on_opponent_effects(e, card_id)) return 0;
    /* abilities.rs:548-555 — `turn_area_movements.iter().rev()
     * .find(|m| m.moved_card_id == card_id)`, then `rec.cause_player_id !=
     * player_id`. Reverse order because Rust reads the LAST such move. */
    for (int i = g->n_turn_area_movements - 1; i >= 0; i--) {
        const RbBatchMovement *m = &g->turn_area_movements[i];
        if (m->moved_card_id != card_id) continue;
        return m->cause_player_id != player;
    }
    return 0;
}

/* ── Trigger each_time_for_member ───────────────────────────────────── */

void rb_trigger_each_time_for_member(GameState *g, int pl,
                                     const char *trigger_substring, int member_card_id) {
    if (!g || pl < 0 || pl > 1) return;
    const RbPlayer *P = &g->p[pl];
    int on_stage = 0;
    for (int s = 0; s < RB_STAGE_SIZE; s++)
        if (P->stage[s] == member_card_id) { on_stage = 1; break; }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[EACH_TIME] pl=%d member=%d trigger='%s' on_stage=%d live_n=%d\n",
                pl, member_card_id, trigger_substring, on_stage, P->live.n);
    if (!on_stage) return;
    for (int i = 0; i < P->live.n; i++) {
        int cid = P->live.cards[i];
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            if (!(rb_card_ability_flags((uint32_t)cid, a) & RB_ABFLAG_AUTO)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (!rb_ability_matches_trigger(&ab, "自動")) { rb_free_ability(&ab); continue; }
            if (!ab.effect) { rb_free_ability(&ab); continue; }
            const char *tt = NULL;
            for (int k = 0; k < ab.effect->n_extra; k++)
                if (ab.effect->extra_k[k] && !strcmp(ab.effect->extra_k[k], "trigger_type"))
                    tt = ab.effect->extra_v[k];
            if (!tt || strcmp(tt, "each_time") != 0) { rb_free_ability(&ab); continue; }
            const char *watch_text = ab.effect->condition ? rb_cond_get_str(ab.effect->condition, "text") : ab.effect->text;
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[EACH_TIME]   live=%d ab=%d watch_text='%s'\n",
                        cid, a, watch_text ? watch_text : "(null)");
            if (!watch_text || !strstr(watch_text, trigger_substring)) { rb_free_ability(&ab); continue; }
            /* abilities.rs:1393-1400 -- the triggering member must satisfy the
               watcher's GROUP filter; Rust accepts ANY of the listed groups. */
            const char *groups[RB_MAX_GROUP_NAMES];
            int n_groups = rb_condition_tree_group_names(ab.effect->condition,
                                                         groups, RB_MAX_GROUP_NAMES);
            if (n_groups > 0) {
                int member_matches = 0;
                for (int gi = 0; gi < n_groups; gi++)
                    if (rb_card_matches_group_str(member_card_id, groups[gi])) {
                        member_matches = 1;
                        break;
                    }
                if (!member_matches) { rb_free_ability(&ab); continue; }
            }
            /* abilities.rs:1616-1631 routes every collected pair through
               trigger_auto_ability_by_index_refs, which lands in
               enqueue_printed_ability -- and THAT is where Rust applies
               `ability_has_remaining_uses` before it records the use. The C
               body built the entry straight from rb_build_ability_queue_entry
               and then recorded a use unconditionally, so a spent once-per-turn
               each_time watcher was re-queued (and re-burned) on every call
               instead of being gated. Mirror the gate. */
            int limit = ab.use_limit < 0 ? 99 : ab.use_limit;
            if (rb_use_limit_reached(&g->queue, cid, a, limit, g->turn)) {
                rb_free_ability(&ab);
                continue;
            }
            int each_time_entry_base = g->queue.n_entries;
            rb_build_ability_queue_entry(g, cid, a, "", (pl == 0) ? "p1" : "p2", "自動", NULL, 0, member_card_id);
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[EACH_TIME]   queued cid=%d ab=%d entries=%d->%d\n",
                        cid, a, each_time_entry_base, g->queue.n_entries);
            if (g->queue.n_entries <= each_time_entry_base) { rb_free_ability(&ab); continue; }
            /* MIGRATED (site 5 of 5) — the gate above is Rust's
               ability_has_remaining_uses, which abilities.rs:971 reads
               inside enqueue_printed_ability; the use itself is NOT spent here.
               It is spent by the UseLimitPhase::Early record in
               pca_resolve_entry, at resolver.rs:1353's position
               (gates.rs:301-310), which is BEFORE the effect runs. That is what
               the old unconditional record was standing in for, and the reason
               the two halves of the old pair could only ever leave together:
               a 「{{ターン1回}}」 each_time watcher that resolved and then
               re-queued on the post-resolution scan would otherwise be
               admitted, because the use was still unspent while its effect
               executed. */
            rb_free_ability(&ab);
        }
    }
}



/* ── Trigger auto abilities for movement ────────────────────────────── */

int rb_trigger_auto_abilities_for_player_with_event(GameState *g, int pl,
                                                     const int *moved_cards, int n_moved,
                                                     int position_change, int energy_placed) {
    if (!g || pl < 0 || pl > 1) return 0;
    /* event_bus.rs:580 -> flush_events_with_mask (:128-129) ->
       collect_pending_player_events (:65-76): a deck refresh marked by
       Player::refresh since the last scan is harvested here, pruning stale
       yell reveals that were shuffled back into main_deck and dispatching the
       DeckRefreshed pure-push watchers. `pushed` is kept apart from the scan's
       own count because Rust captures `queued_before` AFTER the flush
       (event_bus.rs:582) for the deck_emptied_by_effect check below. */
    int pushed = rb_collect_pending_player_events(g);
    const RbPlayer *P = &g->p[pl];
    int queued = 0;
    queued += queue_zone_abilities(g, pl, P->stage, RB_STAGE_SIZE, "自動",
                                   moved_cards, n_moved, position_change, energy_placed, 1, 1);
    queued += queue_zone_abilities(g, pl, P->success.cards, P->success.n, "自動",
                                   moved_cards, n_moved, position_change, energy_placed, 0, 0);
    queued += queue_zone_abilities(g, pl, P->live.cards, P->live.n, "自動",
                                   moved_cards, n_moved, position_change, energy_placed, 0, 0);
    queued += queue_zone_abilities(g, pl, P->hand.cards, P->hand.n, "自動",
                                   moved_cards, n_moved, position_change, energy_placed, 0, 0);
    queued += queue_zone_abilities(g, pl, P->energy.cards, P->energy.n, "自動",
                                   moved_cards, n_moved, position_change, energy_placed, 0, 0);
    queued += queue_moved_cards_abilities(g, moved_cards, n_moved, "自動",
                                          (pl == 0) ? "p1" : "p2",
                                          position_change, energy_placed);
    /* abilities/event_bus.rs:854-870: once the matched autos are queued, a deck
       this effect emptied is refreshed BEFORE those abilities resolve, so a card
       the effect milled into the waitroom is shuffled back and cannot be
       recovered out of it (Q277). `deck_emptied_by_effect` is per seat and is
       consumed here; Rust clears it on the matching player even when nothing
       queued. */
    if (g->deck_emptied_by_effect == pl + 1) {
        if (queued > 0) {
            rb_player_refresh(g, pl);
        }
        g->deck_emptied_by_effect = 0;
    }
    return pushed + queued;
}

int rb_trigger_auto_abilities_for_movement(GameState *g, int pl) {
    if (!g) return 0;
    int n = g->n_recently_moved > RB_MAX_RECENTLY_MOVED ? RB_MAX_RECENTLY_MOVED : g->n_recently_moved;
    /* Copy: the flush inside with_event may re-seed g->recently_moved; Rust's
       `moved` Vec (trigger.rs:464-466) is taken before dispatch. */
    /* Copy: the flush inside with_event may re-seed g->recently_moved; Rust's
       `moved` Vec (trigger.rs:464-466) is taken before dispatch. */
    int batch[RB_MAX_RECENTLY_MOVED];
    for (int i = 0; i < n; i++) batch[i] = g->recently_moved[i];
    int q = rb_trigger_auto_abilities_for_player_with_event(g, pl, batch, n,
                                                           g->position_change_occurred_this_turn, 0);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[MOVE_TRIGGER] pl=%d queued=%d n_moved=%d pce_flag=%d entries=%d\n",
                pl, q, n, g->position_change_occurred_this_turn, g->queue.n_entries);
    return q;
}

void rb_trigger_auto_abilities_for_movement_current(GameState *g) {
    if (!g) return;
    int pl = -1;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        pl = g->queue.actor;
    } else {
        /* Rust trigger_auto_abilities_for_movement_current
           (abilities/trigger.rs:471-478) reads
           `ability_queue.current_entry().map(|e| e.player_id).unwrap_or_default()`
           -- the MOVER seat, never the moved card's owner. The C can be
           mid-answer with the entry already taken (the area_select answer runs
           the swap with queue.cur out of range), and `queue.actor` is the
           surviving copy of that seat (position.rs' opponent:front swap reads
           it too, choice.c:5244). Falling back to the moved card's OWNER
           scanned the victim's seat after an opponent-caused drag, re-arming
           watchers the Rust mover-side scan cannot see (parity_trigger_paths
           S2/S3). Owner stays as the last resort for callers with no ability
           context at all (parity_jidou_watch2 C1, where owner == Rust's seat). */
        if (g->queue.actor >= 0 && g->queue.actor <= 1)
            pl = g->queue.actor;
        else {
            int owner = -1;
            for (int i = g->n_recently_moved - 1; i >= 0 && owner < 0; i--)
                owner = rb_owner_of_card(g, g->recently_moved[i]);
            pl = owner;
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[MOVE_TRIGGER_NOCUR] pl=%d actor=%d n_moved=%d\n",
                    pl, g->queue.actor, g->n_recently_moved);
    }
    if (pl < 0 || pl > 1) return;
    rb_trigger_auto_abilities_for_movement(g, pl);
}

/* ── Trigger auto abilities (queue + drain) ─────────────────────────── */

int rb_trigger_auto_abilities(GameState *g, int actor, const char *trigger) {
    /* Rust dispatch_event_scan (event_bus.rs:574-580) flushes pending player
       events before scanning; the string-trigger scan is the C twin used at
       the performance-phase scan sites (rb_execute_performance_phase). */
    int queued = rb_collect_pending_player_events(g);
    queued += rb_queue_trigger_abilities(g, actor, trigger);
    if (queued > 0) rb_drain_ability_queue(g);
    /* Rust abilities.rs:1917-1921 -- "the re-scan guard's scope is ONE batch.
       Once drained, the key must not survive into the next player action, or it
       vetoes that action's fresh event." The C wrote only the bare field, which
       left the snapshot table holding a batch for a guard that no longer
       existed; rb_clear_just_completed drops both halves. */
    rb_clear_just_completed(g);
    return queued;
}

int rb_fire_auto(GameState *g, int pl) {
    return rb_trigger_auto_abilities(g, pl, "自動");
}

int rb_fire_all_auto(GameState *g, int pl) {
    if (!g) return 0;
    rb_trigger_auto_abilities(g, pl, "自動");
    rb_drain_ability_queue(g);
    return 0;
}

int rb_fire_auto_and_pending(GameState *g, int pl) {
    if (!g) return 0;
    rb_fire_auto(g, pl);
    rb_process_pending_auto_abilities(g);
    return 0;
}

/* ── Event recording ────────────────────────────────────────────────── */

static const struct { int bit; const char *trig; } RB_EV[] = {
    { 1, "エネルギー置いた時" }, { 2, "移動時" }, { 4, "応援時" },
    { 8, "公開時" }, { 16, "覚醒時" }, { 32, "レスト時" },
    { 64, "バトンタッチ時" }, { 128, "除外時" }, { 256, "ターン開始時" },
    { 512, "ドロー時" }, { 1024, "自動" }, { 0, NULL }
};

void rb_record_event(GameState *g, int pl, const char *trig) {
    if (!g || pl < 0 || pl > 1) return;
    for (int i = 0; RB_EV[i].trig; i++)
        if (!strcmp(RB_EV[i].trig, trig)) { g->auto_event_mask[pl] |= RB_EV[i].bit; return; }
}

int rb_fire_recorded_auto(GameState *g, int pl) {
    if (!g || pl < 0 || pl > 1) return 0;
    int total = 0, mask = g->auto_event_mask[pl];
    for (int i = 0; RB_EV[i].trig; i++)
        if (mask & RB_EV[i].bit) total += rb_trigger_auto_abilities(g, pl, RB_EV[i].trig);
    g->auto_event_mask[pl] = 0;
    return total;
}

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
                             Ability *ab, int actor);

/* Re-entry depth of rb_process_current_ability. Rust nests the same way (a
   process_pending_auto_abilities reached from inside an effect's own drain
   re-enters process_current_ability), and the inner resolution would clear
   `activating_card` out from under the outer one. Track the depth so only the
   OUTERMOST resolution clears to None, exactly as Rust's top-level
   process_current_ability -> finish_ability_resolution does. */
static int s_pca_depth = 0;
static int s_pca_outer_activating = -1;

int rb_process_current_ability(GameState *g) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;

    RbQueueEntry *entry = &g->queue.entries[g->queue.cur];
    if (entry->effect_started) {
        if (getenv("RB_MOVE_DEBUG"))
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

    Ability ab;
    /* GAINED-AWARE. rb_decode_card_ability answers 0 for an index at or above
       RB_GAINED_ABILITY_INDEX_BASE, which is indistinguishable from "no such
       printed ability" -- so a queued GAINED ability (a ライブ成功時 draw gained
       at runtime, parity_per_card2 e2) silently resolved to nothing here while
       the queue drain (ability_queue.c:1637) already used the gained-aware
       entry point. `out` is zeroed and owned by this frame either way. */
    if (!rb_resolve_card_ability_at(g, cid, aidx, &ab)) {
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
    if (actor < 0) {
        actor = rb_owner_of_card(g, cid);
        if (actor < 0) actor = g->queue.actor;
    }
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[PROCESS_CURRENT] cid=%d ab=%d owner=%d queue_actor=%d use=%d\n",
                cid, aidx, actor, g->queue.actor, ab.use_limit);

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
    if (s_pca_depth == 0) s_pca_outer_activating = g->activating_card;
    s_pca_depth++;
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
    int resolved_pid = g->queue.actor;
    if (entry->player_id[0] == 'p' &&
        (entry->player_id[1] == '1' || entry->player_id[1] == '2'))
        resolved_pid = entry->player_id[1] - '1';

    int res = pca_resolve_entry(g, entry, cid, aidx, &ab, actor);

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

    s_pca_depth--;
    /* Only the outermost resolution clears the field, matching Rust: a nested
       resolution restores the value its caller had published. */
    g->activating_card = (s_pca_depth == 0) ? -1 : s_pca_outer_activating;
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
extern const AbilityEffect *rb_find_modify_cost(const AbilityEffect *effect,
                                                const char *op, const char *loc);

/* resolver.rs:1425 per_unit_reduction — (units / per_unit_count.max(1)) * amount. */
static int pca_per_unit_reduction(int total_units, int per_unit_count, int unit_amount) {
    if (per_unit_count < 1) per_unit_count = 1;
    return (total_units / per_unit_count) * unit_amount;
}

/* Where a folded cost's one overwritten value lives. The clone is a stack copy
   whose extra_k/extra_v pointers still alias the decoded ability's strings, so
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
    for (int i = 0; i < cost->n_extra; i++) {
        if (cost->extra_k[i] && !strcmp(cost->extra_k[i], "energy_count")) {
            cost->extra_v[i] = ov->value;
            ov->slot = i;
            return;
        }
    }
    /* "energy" is the OTHER wire spelling (cost.c:84-89); overwrite it rather
       than appending a second key, so exactly one amount is readable. */
    for (int i = 0; i < cost->n_extra; i++) {
        if (cost->extra_k[i] && !strcmp(cost->extra_k[i], "energy")) {
            cost->extra_v[i] = ov->value;
            ov->slot = i;
            return;
        }
    }
    if (cost->n_extra >= RB_MAX_EXTRA) return;
    cost->extra_k[cost->n_extra] = (char *)"energy_count";
    cost->extra_v[cost->n_extra] = ov->value;
    ov->slot = cost->n_extra;
    cost->n_extra++;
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
        for (int i = 0; i < mod_cost->n_extra; i++)
            if (mod_cost->extra_k[i] && !strcmp(mod_cost->extra_k[i], "per_unit_count")) {
                per_unit_count = atoi(mod_cost->extra_v[i]);
                break;
            }
    }
    if (per_unit_count < 1) per_unit_count = 1;
    /* count.unwrap_or(1) — the typed count, falling back to 1 when absent. */
    int unit = mod_cost->count >= 0 ? mod_cost->count : 1;
    const char *per_unit_type = NULL;
    for (int i = 0; i < mod_cost->n_extra; i++)
        if (mod_cost->extra_k[i] && !strcmp(mod_cost->extra_k[i], "per_unit_type")) {
            per_unit_type = mod_cost->extra_v[i];
            break;
        }

    if (per_unit_type && !strcmp(per_unit_type, "group_name")) {
        /* distinct_stage_groups("self") — see the note at the call site: Rust's
           "self" never resolves, so this is ALWAYS player 1's stage. */
        int groups = rb_distinct_stage_groups(g, 0);
        int reduction = pca_per_unit_reduction(groups, per_unit_count, unit);
        if (cost->action && !strcmp(cost->action, "pay_energy")) {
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
        cost->action && !strcmp(cost->action, "move_cards")) {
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

/* Set by pca_adjusted_cost_after_modify to tell the caller whether the returned
   clone carries an adjustment (Rust's Option<AbilityEffect>). */
static int pca_cost_folded = 0;

/* resolver.rs:1405-1419 adjusted_cost_after_modify. Returns the clone when a
   per-unit modify_cost applies and leaves pca_cost_folded = 0 otherwise, in
   which case the caller must pay the ORIGINAL cost.

   `ov` is supplied by the CALLER because the clone's rewritten extra_v points
   straight into ov->value: if the buffer died with this frame the clone handed
   back would dangle. */
static AbilityEffect pca_adjusted_cost_after_modify(GameState *g,
                                                   const AbilityEffect *cost,
                                                   const Ability *ability,
                                                   PcaCostOverride *ov) {
    AbilityEffect adjusted = *cost;   /* shallow clone; strings stay shared */
    pca_cost_folded = 0;
    if (!ability || !ability->effect) return adjusted;
    const AbilityEffect *mod_cost = rb_find_modify_cost(ability->effect, NULL, NULL);
    if (!mod_cost) return adjusted;
    /* operation_any() == Some("subtract") && per_unit_any().unwrap_or(false).
       Both are extra reads, matching resolver.c:652-655 exactly. */
    const char *op = NULL;
    int per_unit = 0;
    for (int i = 0; i < mod_cost->n_extra; i++) {
        if (!mod_cost->extra_k[i]) continue;
        if (!strcmp(mod_cost->extra_k[i], "operation")) op = mod_cost->extra_v[i];
        else if (!strcmp(mod_cost->extra_k[i], "per_unit"))
            per_unit = mod_cost->extra_v[i] && !strcmp(mod_cost->extra_v[i], "true");
    }
    if (mod_cost->per_unit > 0) per_unit = 1;
    if (!op || strcmp(op, "subtract") != 0) return adjusted;
    if (!per_unit) return adjusted;
    ov->slot = -1;
    pca_apply_per_unit_cost_reduction(g, &adjusted, mod_cost, ov);
    pca_cost_folded = 1;
    return adjusted;
}

/* Public entry for callers outside this file (engine.c's inline activation).
   Keeps the override buffer on THIS frame so the folded clone never outlives
   the string it points at. Returns rb_pay_cost's result; 1 when there is no
   cost to pay (Rust `Option::None => Ok(())`). */
int rb_pay_cost_adjusted(GameState *g, int actor, Ability *ab) {
    if (!g || !ab || !ab->cost) return 1;
    PcaCostOverride ov;
    ov.slot = -1;
    AbilityEffect folded = pca_adjusted_cost_after_modify(g, ab->cost, ab, &ov);
    int has_fold = pca_cost_folded;
    return rb_pay_cost(g, actor, has_fold ? &folded : ab->cost);
}

/* Whether an effect tree carries a modify_cost node (util.rs::find_modify_cost
   over the ability's effect). engine.c uses it to route ONLY the costs that
   actually need the per-unit fold through rb_pay_cost_with_modify; every other
   activation cost keeps the executor route it has always had. */
int rb_effect_has_modify_cost(const AbilityEffect *effect) {
    return rb_find_modify_cost(effect, NULL, NULL) != NULL;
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
        for (int i = 0; i < mod_cost->n_extra; i++) {
            if (!mod_cost->extra_k[i]) continue;
            if (!strcmp(mod_cost->extra_k[i], "operation"))
                op = mod_cost->extra_v[i];
            else if (!strcmp(mod_cost->extra_k[i], "per_unit"))
                per_unit = mod_cost->extra_v[i] && !strcmp(mod_cost->extra_v[i], "true");
        }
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
                             Ability *abp, int actor) {
    Ability *ab = abp;
    if (getenv("RB_DRAIN_TRACE"))
        fprintf(stderr, "[PCA_ENTRY] cid=%d ab=%d started=%d cost_paid=%d optres=%d pending=%d cur=%d n=%d uses=%d limit=%d\n",
                cid, aidx, entry->effect_started, entry->cost_paid,
                entry->optional_cost_result, g->queue.has_pending,
                g->queue.cur, g->queue.n_entries,
                rb_ability_uses_used(g, cid, aidx), ab->use_limit);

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
            rb_free_ability(ab);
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
        AbilityEffect folded = pca_adjusted_cost_after_modify(g, ab->cost, ab, &cost_ov);
        int has_fold = pca_cost_folded;
        if (!rb_pay_cost(g, actor, has_fold ? &folded : ab->cost)) {
            rb_free_ability(ab);
            g->queue.cur++;
            return 0;
        }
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
            if (g->activation_keepalive_valid) {
                ab->cost = NULL;
                ab->effect = NULL;
            } else {
                g->activation_keepalive = *ab;
                g->activation_keepalive_valid = 1;
            }
            memset(ab, 0, sizeof(*ab));
            rb_free_ability(ab);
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
       scan (rb_process_player_abilities_depth_full), that scan asks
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
         (ab->effect->action && !strcmp(ab->effect->action, "conditional_on_optional")));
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
            !(ab->effect->action &&
              !strcmp(ab->effect->action, "conditional_on_optional")) &&
            rb_can_activate_effect(g, actor, ab->effect, cid)) {
            rb_record_ability_use(g, cid, aidx);
            entry->use_limit_recorded = 1;
        }
        /* The stop leaves the entry DONE, not pending: complete_current()
           (abilities.rs:2049). effect_started alone stops
           rb_drain_ability_queue re-running it but would leave the entry
           "available" to the owner-scoped drain. */
        entry->completed = 1;
        rb_free_ability(ab);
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
        entry->cost_paid = 1;

    if (ab->effect) {
        if (!rb_can_activate_effect(g, actor, ab->effect, cid)) {
            rb_free_ability(ab);
            g->queue.cur++;
            return 0;
        }
        /* §8 Flat ISA native body execution. The single compiler
           cards/compile_flat_isa.py emits ONE opcode stream; the executor
           calls native GameState primitives directly (no AbilityEffect /
           Condition reconstruction, no rb_execute_effect_ex from the VM).
           Resolve (cid, local slot aidx) -> global unique_abilities index ONCE
           here at the boundary; gained abilities (>= index base) are never in
           the printed ROM and fall straight through to the AST path. Gates,
           cost and use-limits above stay on the host (FLAT_VM_ISA.md §6). */
        uint32_t flat_aidx = 0;
#if defined(CDI_DISC_DATA) || defined(RB_ROM_STRINGS) || defined(RB_NO_FLAT_ISA)
        /* Console ROM/disc builds run the single native AST engine only (no
           flat_isa interpreter linked), matching the GBA-model anti-dup plan. */
        if (0) {
#else
        if (aidx >= 0 && aidx < RB_GAINED_ABILITY_INDEX_BASE
            && rb_card_get_ability_idx((uint32_t)cid, aidx, &flat_aidx)
            && rb_flat_isa_run(g, actor, flat_aidx, cid)) {
#endif
            /* native opcode stream executed — no AST */
        } else {
            rb_execute_effect_ex(g, actor, ab->effect, cid);
        }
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
            !(ab->effect && ab->effect->action &&
              !strcmp(ab->effect->action, "conditional_on_optional")) &&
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
        `g->activation_keepalive` + `g->activation_keepalive_valid`, populated by
        engine.c:1240-1252 and by rb_drain_keep_alive (ability_queue.c:1323) and
        released by choice.c:5641-5648 on the `!rb_has_pending_choice(g)` arm.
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
        rb_free_ability(ab);
        return 1;
#endif
        if (g->activation_keepalive_valid) {
            ab->cost = NULL;
            ab->effect = NULL;
        } else {
            g->activation_keepalive = *ab;
            g->activation_keepalive_valid = 1;
        }
        memset(ab, 0, sizeof(*ab));
        rb_free_ability(ab);   /* the transfer above was total: frees nothing */
        return 1;
    }

    /* gates.rs:321-333 UseLimitPhase::Final, reached only when the effect ran to
       completion with nothing left open. */
    if (ab->use_limit > 0 && !entry->use_limit_recorded) {
        rb_record_ability_use(g, cid, aidx);
        entry->use_limit_recorded = 1;
    }

    rb_free_ability(ab);

    g->queue.cur++;
    return 1;
}

/* ── Rule 9.5.3.2 ordering prompt ───────────────────────────────────── */

/* Defined in src/ability/ability_queue.c. `rb_queue_is_entry_available` used to
   be redeclared here as well; that extern is GONE because the function is
   ALREADY exported by include/rabuka.h:1890 and the redeclaration said nothing
   the header does not. The other two are genuinely absent from the header, so
   they are declared here with their exact signatures and this file is the report
   rather than the header:

     BLOCKED-ON: include/rabuka.h — add, beside the other rb_queue_* prototypes
     (around rabuka.h:1890-1900, next to `rb_queue_is_entry_available`):
         const char *rb_queue_entry_player_id(const GameState *g, int index);
         void        rb_queue_clear_completed(GameState *g);

   Definitions are src/ability/ability_queue.c:1123 and :689.
   tests/test_parity_queue_resume.c:41 carries its own copy of the second
   declaration for the same reason and can drop it once the header has both. */
extern const char *rb_queue_entry_player_id(const GameState *g, int index);
extern void rb_queue_clear_completed(GameState *g);

/* The ordering prompt emitter is defined below (Rule 9.5.3.2 section); the scan
   that raises it runs earlier in this file. */
static void rb_emit_auto_ability_choice(GameState *g, const char *player_id,
                                        const int *idxs, int n);

/* abilities.rs:1473-1476 -- collect the queue indices that are (a) still
   available and (b) owned by `pl`, up to `pre_len`. */
static int par_available_for(const GameState *g, int pl, int pre_len,
                             int *out, int max)
{
    const char *pid = (pl == 0) ? "p1" : "p2";
    int n = 0;
    for (int i = 0; i < pre_len && i < g->queue.n_entries && n < max; i++) {
        /* C-only context placeholder (queue_mint_dummy_entry / push_constant_context)
           carries the ability master's player_id for routing but is no standby
           ability: Rust's dummy has an empty player_id (queue.rs:370-371) and
           never matches available_for. Use the mint flag, NOT card_id < 0 --
           Rust's real standby entries may have card_id == None too. */
        if (g->queue.entries[i].is_dummy) continue;
        if (!rb_queue_is_entry_available(g, i)) continue;
        const char *owner = rb_queue_entry_player_id(g, i);
        if (!owner) continue;
        if (strcmp(owner, pid) != 0) continue;
        out[n++] = i;
    }
    return n;
}

int rb_process_player_abilities(GameState *g, int pl) {
    if (!g) return 0;
    if (g->queue.has_pending) return 0;
    /* abilities.rs:1671-1673 — `loop { if !self.ability_queue.is_idle() { break; }`
       is the FIRST statement of the drain body, and it is Rust's only guard
       against re-entering a resolution that is already in flight. It has no C
       counterpart here, and the `has_pending` test above is NOT a substitute:
       it covers only the OPEN-PROMPT case, while the position-answer path
       clears the prompt before it dispatches
       (rb_resume_with_choice_indices_internal -> rb_clear_pending_choice,
       choice.c:4593) and leaves the ability's own entry sitting there with
       effect_started = 1 and completed = 0.

       That gap is what consumed the target="both" opponent arm. The 登場
       SelectPosition prompt and the opponent half share ONE queue entry
       (rb_queue_ensure_current_entry, ability_queue.c:911-946 — Rust's
       pause_for_choice Idle arm, queue.rs:322-327, does not mint an entry
       because one already exists), and the opponent half is parked as that
       entry's owned `pending_actions` tail. Answering the position prompt runs
       rb_move_handle_select_position -> rb_move_fire_debut_side_effects ->
       rb_process_pending_auto_abilities, i.e. this function, from INSIDE the
       entry's own resolution. Rust refuses to drain there (the queue is
       WaitingForChoice, not Idle); the C did not, so par_available_for handed
       the in-flight entry to rb_process_current_ability, which skipped it
       because effect_started is already set, and the `completed = 1` below
       then retired it — which rb_queue_clear_completed (correctly, Rust-style)
       turned into a free of the parked opponent arm. Hence "the card never
       moved": the second prompt could not be raised because the continuation
       that raises it had been dropped.

       The check has to sit HERE, above the `state = RB_QUEUE_RESOLVING` stamp
       below, because that stamp overwrites the very state is_idle() reads —
       put inside the loop instead it would only ever observe the IDLE this
       function writes itself and would never fire, which is what made the C
       copy of the loop look like it had no guard at all. Inside the loop Rust
       re-evaluates on every iteration because start_next()/pause_for_choice()
       move `state` between iterations; in the C each iteration re-stamps
       IDLE at the top of its body, so an in-loop test is self-fulfilling and
       the entry test is the faithful placement.

       Measured across the nine parity suites this guard suppresses exactly 6
       of 1583 calls, all six in parity_full_round2's position-answer path; the
       other 1577 all arrive with the queue Idle and are unaffected.

       Reconcile the two ways Rust can say "not Idle" so the C denies exactly
       the same states. In Rust `is_idle()` and `is_waiting_for_choice()` read
       the SAME field: QueueState::WaitingForChoice { choice } carries the
       Choice, so Rust can never be WaitingForChoice with no choice in hand,
       and the `!is_idle()` test and the `has_pending` test above always agree.

       In the C they are two fields (`state` and `has_pending`) and they can
       disagree: rb_clear_pending_choice (choice.c:4310) drops the prompt
       without touching `state`, so the queue is left stamped
       RB_QUEUE_AWAITING_CHOICE with has_pending = 0. That is not Rust's
       WaitingForChoice — Rust has no such state, because its stamp IS the
       choice — and denying the drain on it suppresses legitimate re-entry:
       measured, it silently cancels the optional-cost prompt in
       parity_cce_gaps's a22a_queue_path_skips_cost and g1_one_wait_member,
       which are green in the pristine build. A stale AWAITING_CHOICE is
       therefore excluded from the deny-set, and the open-prompt case it would
       have covered stays covered by the `has_pending` test above.

       What remains denied is the C's spelling of Rust's ExecutingEffect and
       PayingCost — RB_QUEUE_RESOLVING (the drain's own re-entrancy marker,
       ability_queue.c:1271) and RB_QUEUE_PAYING_COST — plus
       RB_QUEUE_DRAINING, the state the drain parks in when a resolution
       stopped without a prompt (ability_queue.c:1468-1469). */
    if (g->queue.state == RB_QUEUE_RESOLVING ||        g->queue.state == RB_QUEUE_PAYING_COST  ||
        g->queue.state == RB_QUEUE_DRAINING)
        return 0;
    int processed = 0;
    g->queue.actor = pl;
    g->queue.state = RB_QUEUE_RESOLVING;

    /* abilities.rs:1458-1610 -- resolve the player's standby abilities one at
       a time, always taking the oldest still-available entry so that entries
       queued by the current resolution are drained depth-first. The per-pass
       guard mirrors Rust's PCA drain/reprocess limits and keeps a misbehaving
       effect from spinning here forever.
       Rule 9.5.3.2 ordering (abilities.rs:1494-1527) is still NOT emitted
       here. The resolve-first step was ported into the answer handler
       (rb_resolver_handle_auto_ability_selection), but enabling the prompt
       anyway HUNG a full gate run inside condition_evaluation (measured:
       ~9.7 h of CPU before it was killed), so the remaining blocker is not
       just the handler: the C pending list does not reproduce Rust's coherent
       per-seat execution context. Do not re-enable without a bounded retry. */
    if (rb_ability_debug_enabled() && g->queue.n_entries > 0) {
        fprintf(stderr, "[PCA_ENTER] pl=%d state=%d pending=%d cur=%d n=%d\n",
                pl, g->queue.state, g->queue.has_pending, g->queue.cur, g->queue.n_entries);
        for (int i = 0; i < g->queue.n_entries && i < 4; i++) {
            const RbQueueEntry *e = &g->queue.entries[i];
            fprintf(stderr, "[PCA_ENTRY] pl=%d i=%d cid=%d ab=%d pid='%s' cpid='%s' "
                            "started=%d completed=%d park_n=%d resolver=%d\n",
                    pl, i, e->card_id, e->ability_idx, e->player_id, e->choice_player_id,
                    e->effect_started, e->completed, e->pending_actions_n, e->has_resolver);
        }
    }
    for (int guard = 0; guard < 200; guard++) {
        int pre_len = g->queue.n_entries;
        int avail[RB_QUEUE_DEPTH];
        int n_avail = par_available_for(g, pl, pre_len, avail, RB_QUEUE_DEPTH);
        if (n_avail == 0) break;
        if (n_avail >= 2) {
            /* Rule 9.5.3.2 ordering prompt (Rust abilities.rs:1755-1788). */
            rb_emit_auto_ability_choice(g, (pl == 0) ? "p1" : "p2", avail, n_avail);
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            break;
        }
        int idx = avail[0];
        if (rb_ability_debug_enabled()) {
            const RbQueueEntry *e = &g->queue.entries[idx];
            fprintf(stderr, "[PCA_PICK] pl=%d idx=%d n=%d cid=%d ab=%d pid=%s "
                            "started=%d completed=%d park_n=%d has_resolver=%d\n",
                    pl, idx, g->queue.n_entries, e->card_id, e->ability_idx,
                    e->player_id, e->effect_started, e->completed,
                    e->pending_actions_n, e->has_resolver);
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SCAN_SET_CUR] pl=%d idx=%d n=%d pending=%d\n",
                    pl, idx, g->queue.n_entries, g->queue.has_pending);
        g->queue.cur = (uint8_t)idx;
        g->queue.state = RB_QUEUE_IDLE;
        rb_process_current_ability(g);
        /* queue.rs:143-156: after EACH resolved ability Rust clears the
           recently-moved batch (and the appeared batch, keeping only a `-1`
           marker when something appeared) BEFORE testing has_pending_choice.
           The C only did this in rb_drain_ability_queue's effect path
           (ability_queue.c:2172-2179), not on the process_current_ability
           path, so a resolution that paused on a prompt left the triggering
           batch in place. The answer then moved cards into that stale batch
           and the post-move scan re-triggered the already-resolved watcher
           (parity_jidou_life B1/B3: Rino re-queued herself after the
           reposition and left a second prompt open). */
        int had_appearances = g->n_recently_appeared > 0;
        g->n_recently_moved = 0;
        g->n_recently_appeared = 0;
        if (had_appearances) {
            g->recently_appeared[0] = -1;
            g->n_recently_appeared = 1;
        }
        if (g->queue.has_pending) {
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            break;
        }
        /* Rust's resolve_ability -> ability_queue.complete_current() marks the
           standby entry done; without it the next pass would re-resolve it and
           the owner's other entries would be resolved twice (once per player
           pass in process_pending_auto_abilities). */
        if (idx >= 0 && idx < g->queue.n_entries) {
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[DRAIN_LOOP_DONE] idx=%d cid=%d ab=%d\n", idx,
                        g->queue.entries[idx].card_id, g->queue.entries[idx].ability_idx);
            g->queue.entries[idx].completed = 1;
        }
        processed++;
    }

    /* Rust's process_player_abilities_depth (abilities.rs:1660-1872) ends at
       `self.just_completed_ability_key = None; self.just_completed_moved.clear();`
       — it does NOT touch `entries` or `current_index` on the way out. The one
       transition that does touch them is `complete_current()`
       (queue.rs:437-451), which the C models as `entry.completed = 1` in the
       loop above plus the `cur++` inside rb_process_current_ability.

       So the ONLY thing this exit owes the queue is the state: the function
       entered with state = RB_QUEUE_RESOLVING (a C stand-in for Rust's
       `!is_idle() { break; }` entry test), and Rust's complete_current leaves
       the queue Idle. Restoring IDLE here is that; anything else — in
       particular truncating `entries` — is data Rust does not destroy, and
       destroying it silently deletes the entries the OTHER seat owns plus any
       entry parked mid-resolution behind an open prompt (the target="both"
       opponent arm minted by rb_queue_ensure_current_entry). That is why a
       `position_change:opponent:` answer reached from
       rb_move_handle_select_position -> rb_move_fire_debut_side_effects found
       an empty queue: the arm was parked correctly one frame earlier and was
       dropped by the auto-ability scan that ran between the pause and the
       answer.

       The queue-shape transition Rust actually performs here lives in the
       CALLER, at abilities.rs:1901 `clear_completed()` — retain the
       uncompleted entries, drop the completed ones — and is reproduced in
       rb_process_pending_auto_abilities below. */
    if (!g->queue.has_pending) g->queue.state = RB_QUEUE_IDLE;

    return processed;
}

/* The fully-drained tail of a trigger batch, shared by
   rb_process_pending_auto_abilities and the choice-answer path.

   Rust retires three pieces of one-batch state at queue.rs:241-250:
     clear_completed()                    -> completed entries are dropped
     just_completed_ability_key = None    -> the re-scan guard
     just_completed_moved.clear()
     this_batch_triggered_ability_ids.clear()

   The answer path used to reach this only by re-entering
   rb_process_pending_auto_abilities, but that re-entry ALSO runs the post-loop
   TAS scan over the still-set recently_moved batch. Measured: parity_look_reveal
   test_look_and_select_any_number_and_max went red (the second, max-clamped
   prompt was consumed by the extra scan) while parity_mill_deck's Q233 only
   needed the cleanup. This function is the cleanup without the scan. */
void rb_batch_end_cleanup(GameState *g) {
    if (!g) return;
    if (getenv("RB_MOVE_DEBUG") && g->n_batch_triggered_keys > 0)
        fprintf(stderr, "[BATCH_KEY_CLEAR] batch_end_cleanup n=%d entries=%d ra=%p\n",
                g->n_batch_triggered_keys, g->queue.n_entries, __builtin_return_address(0));
    rb_queue_clear_completed(g);
    rb_clear_just_completed(g);
    g->n_batch_triggered_keys = 0;
}

int rb_process_pending_auto_abilities(GameState *g) {
    if (!g) return 0;
    if (rb_ability_debug_enabled())
        fprintf(stderr, "[AUTO_PROCESS_ENTER] state=%d pending=%d cur=%d n=%d\n",
                g->queue.state, g->queue.has_pending, g->queue.cur, g->queue.n_entries);
    if (g->queue.has_pending) return 0;
    int total = 0;
    /* abilities.rs:1885 — the ACTIVE seat resolves all of its standby
       abilities first, one at a time. */
    total += rb_process_player_abilities(g, 0);
    /* abilities.rs:1887-1889 — a prompt left open by the active seat returns
       from Rust's process_pending_auto_abilities BEFORE the non-active pass
       and BEFORE clear_completed. Reproducing the early return (rather than
       falling through to the second seat) is what keeps the p2 pass from
       re-entering the drain behind p1's still-open prompt. */
    if (g->queue.has_pending) return total;
    /* abilities.rs:1891-1900 — then the non-active seat, and only when the
       queue actually holds one of its entries. */
    total += rb_process_player_abilities(g, 1);
    /* abilities.rs:1901 `self.ability_queue.clear_completed()` — the ONLY
       queue-shape transition in this whole call chain:
         entries.retain(|e| !e.completed);
         if current_index > entries.len() { current_index = 0; }
       queue.rs:455-460. `retain` KEEPS every entry that has not completed, so
       an entry that was enqueued for the other seat — or one parked
       mid-resolution behind an open prompt — survives the scan. Rust never
       truncates here, which is precisely why the C's `n_entries = 0` was
       invisible: nothing in Rust drops an uncompleted entry at this
       boundary.

       The drop that retain performs is real, not bookkeeping: a completed
       entry owns its `pending_actions` deep clones (Vec<AbilityEffect>), and
       Rust frees them when retain removes the entry. rb_queue_clear_completed
       does the same via entry_clear_pending_actions, so the completed entries
       this call retires release their parked effects here instead of leaking.

       It runs on the non-active-pending path too, exactly as Rust does:
       abilities.rs:1899 is followed by :1901 with no has_pending_choice test
       between them. */
    rb_queue_clear_completed(g);
    /* queue.rs:246-250 -- Bug B: the re-scan guard's scope is ONE batch. Once
       the batch is drained the key and its movement snapshot must not survive
       into the next player action, or they veto that action's fresh event.
       Measured on parity_mill_deck's Q233 re-trigger: the second discard event
       repeated the same filler batch, so the stale guard matched and the
       ability was never re-enqueued (Rust clears it at the end of the batch and
       re-fires). Rust clears only on the fully-drained path, which is exactly
       this point -- the early returns above (open prompt / pending) keep it.
       batch_triggered keys live for one batch too (queue.rs:236-243): they are
       kept through the post-loop TAS re-entry and cleared once the batch is
       drained. The C only cleared them at the start of the yell and generic
       trigger scans and on a stage position swap, so a movement batch's keys
       vetoed the NEXT batch (measured: Q233 scanned [QZ_TAIL] dup=1).
       rb_batch_end_cleanup is the shared tail; see its definition for why the
       answer path calls it directly instead of re-entering this function. */
    rb_batch_end_cleanup(g);
    return total;
}

/* ── process_player_abilities_depth (bounded recursion) ─────────────── */

int rb_process_player_abilities_depth(GameState *g, int pl, int max_depth) {
    if (!g || max_depth <= 0) return 0;
    return rb_process_player_abilities(g, pl);
}

/* ─- Pending-choice helpers ─────────────────────────────────────────── */





void rb_queue_reset(GameState *g) {
    if (!g) return;
    /* LEAK, second site of the same bug class. This IS a legitimate `entries`
       truncation — it is the counterpart of Rust's `AbilityQueue::clear`
       (queue.rs:188-192), which is `self.entries.clear()` plus
       `state = Idle` plus `current_index = 0`. The defect is that a `Vec::clear`
       DROPS each element, and a queue entry OWNS its `pending_actions` deep
       clones (Vec<AbilityEffect>), whereas the C reached for the bare
       `n_entries = 0`: every slot became unreachable without running the drop,
       so each parked AbilityEffect leaked. Flag the entries completed and hand
       them to rb_queue_clear_completed, which is the same
       `entries.retain(|e| !e.completed)` Rust runs at abilities.rs:1901 and, with
       every entry flagged, degenerates to `entries.clear()` — drop included.
       The field writes below then restore what `clear()` also resets. */
    for (int i = 0; i < g->queue.n_entries; i++)
        g->queue.entries[i].completed = 1;
    rb_queue_clear_completed(g);
    g->queue.cur = 0;
    g->queue.has_pending = 0;
    g->queue.state = RB_QUEUE_IDLE;
    /* n_uses / use_turn are deliberately NOT cleared here. Rust's
       AbilityQueue::clear (queue.rs:188-192) only clears entries, state and
       current_index; the turn-limited use map lives on GameState and is reset
       at the TURN boundary (which rb_record_use detects itself through
       `use_turn != cur_turn`). Clearing them on every queue reset let a
       turn-limited ability re-fire indefinitely inside one turn -- measured in
       parity_zone_source B_mixed: the same 起動 activated six times in one
       drain with [USE_REC] before=0 every time. */
    g->queue.sel_owner = -1;
    g->queue.choice_entry = -1;
}

/* ── apply_ability_effects ──────────────────────────────────────────── */

int rb_apply_ability_effects(GameState *g, int actor, const Ability *ab, int host_cid) {
    if (!g || !ab || !ab->effect) return 0;
    rb_compound_sequential(g, actor, ab->effect, host_cid);
    return 1;
}

/* ─- trigger_instance_count ────────────────────────────────────────── */

static const char *rb_trigger_kind_to_token(int kind) {
    switch (kind) {
        case RB_TK_ACTIVATION: return "起動";
        case RB_TK_AUTO:       return "自動";
        case RB_TK_CONSTANT:   return "常時";
        case RB_TK_DEBUT:      return "デビュー";
        case RB_TK_LIVE_START: return "ライブ開始時";
        case RB_TK_LIVE_SUCCESS:return "ライブ成功時";
        case RB_TK_MAIN:       return "メイン";
        case RB_TK_BATON_TOUCH:return "バトンタッチ時";
        default:               return "自動";
    }
}

/* ─- collect_constant_hand / collect_live_modifiers ─────────────────── */

int rb_collect_constant_hand(const GameState *g, int actor, AbilityEffect *out, int max) {
    (void)out; (void)max;
    if (!g) return 0;
    int found = 0;
    const RbPlayer *P = &g->p[actor];
    for (int s = 0; s < RB_STAGE_SIZE; s++) {
        int cid = P->stage[s];
        if (cid < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            if (!(rb_card_ability_flags((uint32_t)cid, a) & RB_ABFLAG_CONSTANT)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (constant_pair_matches(&ab) && ab.effect) {
                apply_constant_node((RbMods *)&g->mods, cid, ab.effect);
                found++;
            }
            rb_free_ability(&ab);
        }
    }
    return found;
}

int rb_collect_live_modifiers(const GameState *g, int actor, AbilityEffect *out, int max) {
    (void)out; (void)max;
    if (!g || actor < 0 || actor > 1) return 0;
    int found = 0;
    const RbPlayer *P = &g->p[actor];
    int ids[RB_MAX_ZONE * 2];
    int n = 0;
    for (int i = 0; i < P->live.n && n < (int)(sizeof(ids)/sizeof(ids[0])); i++)
        ids[n++] = P->live.cards[i];
    for (int i = 0; i < P->success.n && n < (int)(sizeof(ids)/sizeof(ids[0])); i++)
        ids[n++] = P->success.cards[i];
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        if (cid < 0) continue;
        int nab = rb_card_num_abilities((uint32_t)cid);
        for (int a = 0; a < nab; a++) {
            if (!(rb_card_ability_flags((uint32_t)cid, a) & RB_ABFLAG_CONSTANT)) continue;
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)cid, a, &ab)) continue;
            if (constant_pair_matches(&ab) && ab.effect) {
                apply_constant_node((RbMods *)&g->mods, cid, ab.effect);
                found++;
            }
            rb_free_ability(&ab);
        }
    }
    return found;
}





/* ── Misc ───────────────────────────────────────────────────────────── */



void rb_queue_set_pending_choice(GameState *g, const RbChoice *choice) {
    if (!g || !choice) return;
    g->queue.pending = *choice;
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
}

/* NOTE: rb_queue_pause_for_choice lives in src/ability/ability_queue.c
   (single owner; deleted duplicate here 2026-09-14). */















/* ─- pending-choice JSON ─────────────────────────────────────────────── */

void rb_get_pending_choice_json(const GameState *g, char *buf, size_t buf_sz) {
    if (!buf || buf_sz == 0) return;
    buf[0] = '\0';
    if (!g || !g->queue.has_pending) return;
    const RbChoice *ch = &g->queue.pending;
    const char *kind_str = "none";
    switch (ch->kind) {
        case RB_CHOICE_SELECT_CARD:      kind_str = "select_card"; break;
        case RB_CHOICE_SELECT_TARGET:    kind_str = "select_target"; break;
        case RB_CHOICE_SELECT_HEART_COLOR: kind_str = "select_heart_color"; break;
        case RB_CHOICE_SELECT_NUMBER:    kind_str = "select_number"; break;
        case RB_CHOICE_SELECT_POSITION:  kind_str = "select_position"; break;
        case RB_CHOICE_SELECT_AUTO_ABILITY: kind_str = "select_auto_ability"; break;
        default: break;
    }
    snprintf(buf, buf_sz,
        "{\"kind\":\"%s\",\"zone\":\"%s\",\"card_type\":\"%s\","
        "\"count\":%d,\"allow_skip\":%d,\"target\":\"%s\","
        "\"description\":\"%s\",\"route\":%d}",
        kind_str, ch->zone, ch->card_type,
        ch->count, ch->allow_skip, ch->target,
        ch->description, (int)ch->route);
}

/* ─- entry_choice_card_no / entry_conditional_choice ────────────────── */

RbChoiceRoute rb_entry_choice_card_no(const GameState *g) {
    if (!g || !g->queue.has_pending) return RB_ROUTE_NONE;
    return g->queue.pending.route;
}

int rb_entry_conditional_choice(const GameState *g) {
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    return g->queue.entries[g->queue.cur].optional_cost_result;
}

/* ─- build_ability_queue_entry (public) ──────────────────────────────── */

void rb_build_ability_queue_entry_public_full(GameState *g, int card_id, int ability_idx,
                                              const char *card_no, int player_id,
                                              int trigger_type) {
    if (!g || card_id < 0) return;
    int idx = g->queue.n_entries;
    if (idx >= RB_QUEUE_DEPTH) return;
    RbQueueEntry *e = &g->queue.entries[idx];
    memset(e, 0, sizeof(*e));
    e->card_id = card_id;
    e->ability_idx = ability_idx;
    e->completed = 0;
    e->cost_paid = 0;
    e->optional_cost_result = -1;
    /* Same owner-stamp rule as rb_build_ability_queue_entry and the gained arm
       of rb_trigger_auto_ability above: `player_id` is a parameter here but was
       never written, so the entry was invisible to the owner-scoped drain. */
    snprintf(e->player_id, sizeof(e->player_id), "%s", player_id == 0 ? "p1" : "p2");
    g->queue.n_entries++;
}

/* ─- queue_trigger_abilities (internal) ─────────────────────────────── */

int rb_queue_trigger_abilities(GameState *g, int pl, const char *trigger) {
    if (!g || !trigger) return 0;
    int total = 0;
    const RbPlayer *P = &g->p[pl];
    /* Rust derives the energy_placed flag from the movement batch
       (core/game_state/mod.rs:1369-1373); the C field was never written. */
    const int energy_placed = rb_batch_has_effect_energy_placement(g);
    total += queue_zone_abilities(g, pl, P->stage, RB_STAGE_SIZE, trigger,
                                  g->recently_moved, g->n_recently_moved,
                                  g->position_change_occurred_this_turn,
                                  energy_placed,
                                  1, 1);
    total += queue_zone_abilities(g, pl, P->success.cards, P->success.n, trigger,
                                  g->recently_moved, g->n_recently_moved,
                                  g->position_change_occurred_this_turn,
                                  energy_placed,
                                  0, 0);
    total += queue_zone_abilities(g, pl, P->live.cards, P->live.n, trigger,
                                  g->recently_moved, g->n_recently_moved,
                                  g->position_change_occurred_this_turn,
                                  energy_placed,
                                  0, 0);
    total += queue_zone_abilities(g, pl, P->hand.cards, P->hand.n, trigger,
                                  g->recently_moved, g->n_recently_moved,
                                  g->position_change_occurred_this_turn,
                                  energy_placed,
                                  0, 0);
    total += queue_zone_abilities(g, pl, P->energy.cards, P->energy.n, trigger,
                                  g->recently_moved, g->n_recently_moved,
                                  g->position_change_occurred_this_turn,
                                  energy_placed,
                                  0, 0);
    total += queue_moved_cards_abilities(g, g->recently_moved, g->n_recently_moved,
                                         trigger, (pl == 0) ? "p1" : "p2",
                                         g->position_change_occurred_this_turn,
                                         energy_placed);
    return total;
}

/* ─- process_player_abilities_depth (full loop) ─────────────────────── */

/* Rule 9.5.3 -- build the AutoAbilityOption list and park the ordering prompt.
   Rust, core/game_state/abilities.rs:1755-1788, inside
   process_player_abilities_depth:

       if let Some(second) = second {
           let options = once(idx).chain(once(second)).chain(available_indices)
               .filter_map(|idx| {
                   let entry = self.ability_queue.get_entry(idx)?;
                   let cid = entry.card_id.unwrap_or(0);
                   let card_name = self.card_database.get_card(cid)
                       .map(|c| c.name.to_string())
                       .unwrap_or_else(|| entry.card_no.to_string());
                   Some(AutoAbilityOption { card_name,
                       ability_text: entry.ability.full_text.clone(),
                       queue_index: idx, card_id: entry.card_id })
               }).collect();
           let choice = Choice::SelectAutoAbility {
               player_id: player_id.to_string(), options,
               description: "...順番を選択してください。".to_string(),
               description_en: Some("Multiple auto abilities triggered simultaneously. \
                                    Choose the order to use them.".to_string()),
               description_ja: Some("...順番を選択してください。".to_string()),
           };
           self.ability_queue.pause_for_auto_ability_choice(choice);
           break;
       }

   Three things about that are load-bearing, and each is reproduced rather than
   approximated.

   (1) The list is over AVAILABLE entries of THIS player only. Rust filters on
       `is_entry_available(i) && entry_player_id(i) == Some(player_id)`, so an
       entry belonging to the other seat is never an option even when it sits
       between two of this seat's entries in the queue.

   (2) `first` and `second` are drawn off the SAME filtered iterator, so the head
       of the list is the entry that WOULD have been promoted had there been no
       tie -- `promote_entry_by_abs(idx)` sits on the line immediately after this
       branch (abilities.rs:1789). That is what makes "the player reorders the
       tie, and only the tie" true rather than accidental.

   (3) `player_id` here is the NORMALISED id ("p1"/"p2"), not the raw
       "player1"/"player2" the public entry point takes -- the same
       normalisation at abilities.rs:1711-1715.

   `queue.cur = 0` is the one thing Rust does not do, and it is a representation
   choice, not a behaviour change. `cur` is unread for the whole park:
   rb_queue_current_entry_mut and rb_queue_has_resolver both bail while
   `auto_ability` is set, which is how the C reproduces Rust's
   "WaitingForAutoAbilityChoice yields no current_entry". The answer path
   (rb_resolver_handle_auto_ability_selection, src/ability/choice.c) has to turn
   a selected OPTION into a queue index, and it computes `queue.cur + selected`
   with a fallback to `selected` as an absolute index. With cur = 0 that is
   `selected`, i.e. the absolute queue index recorded in auto_option_queue_index,
   and the swap it performs leaves the chosen entry at the head -- which is the
   whole of Rust's effect here, because the scan that runs after the answer
   re-derives `first` from scratch over the reordered queue. Nothing downstream
   can observe the 0. */
static void rb_emit_auto_ability_choice(GameState *g, const char *player_id,
                                        const int *idxs, int n) {
    if (!g || !idxs || n < 2) return;
    if (n > RB_MAX_AUTO_ABILITY_OPTIONS) n = RB_MAX_AUTO_ABILITY_OPTIONS;

#ifndef RB_PROFILE_TIGHT
    AutoAbilityOption opts[RB_MAX_AUTO_ABILITY_OPTIONS];
    memset(opts, 0, sizeof opts);
#endif

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
    if (!ch_heap) return;
#define ch (*ch_heap)
#else
    RbChoice ch;
#endif
    memset(&ch, 0, sizeof ch);
    ch.kind       = RB_CHOICE_SELECT_AUTO_ABILITY;
    ch.actor      = (player_id[1] == '2') ? 1 : 0;
    snprintf(ch.target_player_id, sizeof ch.target_player_id, "%s", player_id);
    snprintf(ch.description, sizeof ch.description, "%s",
             "複数の自動能力が同時に発動しました。使用する順番を選択してください。");
    snprintf(ch.description_en, sizeof ch.description_en, "%s",
             "Multiple auto abilities triggered simultaneously. Choose the order to use them.");
    snprintf(ch.description_ja, sizeof ch.description_ja, "%s",
             "複数の自動能力が同時に発動しました。使用する順番を選択してください。");

    int n_opts = 0;
    for (int i = 0; i < n; i++) {
        const RbQueueEntry *e = &g->queue.entries[idxs[i]];
#ifdef RB_PROFILE_TIGHT
        AutoAbilityOption o_single;
        memset(&o_single, 0, sizeof o_single);
        AutoAbilityOption *o = &o_single;
#else
        AutoAbilityOption *o = &opts[n_opts];
#endif
        int cid = e->card_id;

        /* Rust reads the card_name from the SAME database read the menu uses, and
           falls back to `entry.card_no.to_string()` when the id has no record. The
           C queue entry carries no card_no field (RbQueueEntry has card_id and
           ability_idx only), so the fallback is recovered from the card_no string
           on the record; an id with no record at all yields "". */
        char card_no[32];
        card_no[0] = '\0';
        /* ZEROED, because rb_free_card below runs on BOTH paths. `card` used to
         * be an uninitialised local: when `cid < 0` (a minted DUMMY entry --
         * ability_queue.c queue_mint_dummy_entry stores card_id -1) the
         * short-circuited getter never ran, and rb_free_card freed its
         * indeterminate pointer fields. That is a wild free: it corrupts the
         * heap or faults outright (measured: an access-violation crash during a
         * real match's live-start auto-ability ordering prompt, on an entry
         * with cid=-1 ab=-1). Rust has no equivalent -- its entry card is an
         * Option<i16> and the Card is only ever read when it is Some. The
         * zeroed struct is the C idiom for "nothing owned", and rb_free_card
         * on it frees NULLs. */
        Card card;
        memset(&card, 0, sizeof(card));
        int have_card = (cid >= 0) && rb_card_get_card_by_id(cid, &card);
        if (have_card) {
            const char *nm = rb_card_string(card.name_idx);
            snprintf(o->card_name, sizeof o->card_name, "%s", nm ? nm : "");
            const char *no = rb_card_string(card.card_no_idx);
            snprintf(card_no, sizeof card_no, "%s", no ? no : "");
        }
        rb_free_card(&card);
        if (!have_card) snprintf(o->card_name, sizeof o->card_name, "%s", card_no);
        o->card_id     = have_card ? cid : -1;
        o->has_card_id = have_card;
        o->queue_index = idxs[i];

        /* `entry.ability.full_text`, decoded through the same call
           rb_process_current_ability uses (:2926) so the option text and the
           resolved text cannot come from two different decoders. */
        if (cid >= 0) {
            Ability ab;
            if (rb_decode_card_ability((uint32_t)cid, e->ability_idx, &ab)) {
                if (ab.full_text)
                    snprintf(o->ability_text, sizeof o->ability_text, "%s", ab.full_text);
                rb_free_ability(&ab);
            }
        }

        /* The one-line option label. game_setup.rs:1458 renders
           `action_desc!("{}: {}", opt.card_name, description)`; description here
           is the JA ordering prompt, which is the same string already in
           ch.description, so this is byte-identical to the Rust label as far as
           the C's carrier goes. The explicit precisions are load-bearing and not
           cosmetic: RbChoice.characters is char[16][32], so Rust's unbounded
           label does not fit, and without them GCC warns that the copy may be
           truncated. What is dropped is the tail of a 512-byte prompt; what is
           kept is the card name, which is the part the player is actually
           choosing between. */
        snprintf(ch.characters[n_opts], sizeof ch.characters[n_opts], "%.12s: %.16s",
                 o->card_name, ch.description);
        ch.auto_option_queue_index[n_opts] = o->queue_index;
        n_opts++;
    }
    ch.n_characters   = n_opts;
    ch.n_auto_options = n_opts;

    g->queue.cur = 0;
    rb_queue_pause_for_auto_ability_choice(g, &ch);
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
}

/* Rule 9.5.3.2 ordering prompt for the generic drain (ability_queue.c).
   The drain walks entries itself and never ran the ordering scan, so two
   standby entries for one seat that a resume had just enqueued (e.g. two
   copies of an Auto watcher whose trigger_instance_count multiplicity is 2)
   were resolved silently in queue order where Rust raises SelectAutoAbility
   (measured: maki_optional_self_wait_cost_opponent_own_wait_test,
   maki_debut_pay_cost_opponent_waits_one). Count the entries the drain would
   still execute for `pl` (not started, not completed, real card) and raise
   the prompt over them when there are two or more. Returns 1 when a prompt
   was raised and the drain must stop. */
int rb_queue_try_auto_order_prompt(GameState *g, int pl) {
    if (!g || pl < 0 || pl > 1) return 0;
    /* Rust never evaluates a Rule 9.5.3.2 tie while a choice is open:
       process_pending_auto_abilities (abilities.rs:1885) begins with
       `if self.has_pending_choice() { return; }` and process_player_abilities_depth
       (queue.rs:39) begins with `if !self.ability_queue.is_idle() { break; }`.
       The C's drain is re-entered mid-resolution (state=3, pending=1) from
       rb_resolver_clear_choice_state_and_resume while a cost SelectCard is
       already parked; raising a second SelectAutoAbility there clobbered that
       prompt and re-prompted forever (measured: parity_cce_gaps a7/a8). */
    if (g->queue.has_pending || g->queue.state == RB_QUEUE_AWAITING_CHOICE) return 0;
    const char *short_id = (pl == 0) ? "p1" : "p2";
    const char *long_id  = (pl == 0) ? "player1" : "player2";
    int avail[RB_QUEUE_DEPTH];
    int n = 0;
    for (int i = 0; i < g->queue.n_entries && n < RB_QUEUE_DEPTH; i++) {
        const RbQueueEntry *e = &g->queue.entries[i];
        if (e->completed || e->effect_started) continue;
        if (e->is_dummy) continue;
        if ((e->cost_paid || e->cond_failed_at_enqueue) && getenv("RB_DRAIN_TRACE"))
            fprintf(stderr, "[AUTO_ORDER_SKIP] idx=%d cid=%d ab=%d cost_paid=%d condfail=%d\n",
                    i, (int)e->card_id, (int)e->ability_idx,
                    (int)e->cost_paid, (int)e->cond_failed_at_enqueue);
        /* An entry whose COST was just answered is mid-resolution, not a fresh
           standby: the drain is re-entering it to run the effect it owes
           (ability_queue.c:2143-2176, "the entry is left OPEN, only stamped
           cost_paid, so the drain ... resumes this entry and executes the
           effect exactly once"). Rust's Rule 9.5.3.2 tie-check runs only
           inside process_player_abilities_depth when the queue is IDLE
           (queue.rs:39 `if !self.ability_queue.is_idle() { break; }`) --
           a resumed cost answer goes through resume_queue_with_choice ->
           FinishPaid -> run_ability_effect on THAT entry first, so the other
           standby entry never joins it in an ordering prompt. Counting a
           cost_paid entry here raised a phantom SelectAutoAbility where Rust
           had the resumed effect's own prompt (measured: q30_multiple_same_
           name_only_one_buffed, other_same_name_not_buffed,
           same_name_target_excludes_different_name_and_opponent_instances,
           two_distinct_groups_no_effect). */
        if (e->cost_paid) continue;
        /* Not a real standby ability when Rust's scan would have dropped it
           (watch mask / prefilter): see the field note in rabuka.h. */
        if (e->cond_failed_at_enqueue) continue;
        const char *owner = rb_queue_entry_player_id(g, i);
        if (!owner) continue;
        if (strcmp(owner, short_id) && strcmp(owner, long_id)) continue;
        avail[n++] = i;
    }
    if (n < 2) return 0;
    if (getenv("RB_DRAIN_TRACE")) {
        fprintf(stderr, "[AUTO_ORDER_PROMPT] pl=%d n=%d", pl, n);
        for (int k = 0; k < n; k++) {
            const RbQueueEntry *e = &g->queue.entries[avail[k]];
            const char *ow = rb_queue_entry_player_id(g, avail[k]);
            fprintf(stderr, " [#%d cid=%d ab=%d owner=%s started=%d completed=%d condfail=%d]",
                    avail[k], (int)e->card_id, (int)e->ability_idx,
                    ow ? ow : "-", (int)e->effect_started, (int)e->completed,
                    (int)e->cond_failed_at_enqueue);
        }
        fprintf(stderr, " qn=%d\n", g->queue.n_entries);
    }
    rb_emit_auto_ability_choice(g, short_id, avail, n);
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    return 1;
}

int rb_process_player_abilities_depth_full(GameState *g, int pl, int max_depth) {
    if (!g || max_depth <= 0) return 0;
    const char *player_id = (pl == 0) ? "player1" : "player2";
    int processed = 0;
    int depth = 0;
    while (depth < max_depth) {
        depth++;
        int pre_len = g->queue.n_entries;
        int available = 0;
        int avail_idx[RB_QUEUE_DEPTH];
        int n_avail = 0;
        for (int i = 0; i < g->queue.n_entries; i++)
            if (!g->queue.entries[i].completed && !g->queue.entries[i].is_dummy &&
                (g->queue.entries[i].player_id[0] == '\0' ||
                 !strcmp(g->queue.entries[i].player_id, player_id) ||
                 !strcmp(g->queue.entries[i].player_id, (pl == 0) ? "p1" : "p2"))) {
                available++;
                if (n_avail < RB_QUEUE_DEPTH) avail_idx[n_avail++] = i;
            }
        if (available == 0) break;
        if (n_avail >= 2) {
            /* Rule 9.5.3 (abilities.rs:1755-1788): a tie is the PLAYER's to
               order. The pre-Rule-9.5.3 body resolved the first available entry
               silently, which silently discarded every other tied ability's
               ordering -- and, because the whole scan then returned on the open
               prompt, it also discarded the OTHER entries' ability to resolve at
               all until something answered. */
            rb_emit_auto_ability_choice(g, (pl == 0) ? "p1" : "p2",
                                        avail_idx, n_avail);
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            return processed;
        }
        for (int i = 0; i < g->queue.n_entries; i++) {
            if (g->queue.entries[i].completed) continue;
            g->queue.cur = i;
            g->queue.actor = pl;
            g->queue.state = RB_QUEUE_RESOLVING;
            if (rb_process_current_ability(g)) processed++;
            if (g->queue.has_pending) {
                g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                return processed;
            }
            /* Depth-first drain: check for newly enqueued entries */
            int new_count = 0;
            for (int j = pre_len; j < g->queue.n_entries; j++)
                if (!g->queue.entries[j].completed) new_count++;
            if (new_count > 0) {
                /* Re-enter loop to process newly queued entries */
                break;
            }
        }
        /* Post-loop batch scan. The energy flag is derived from the batch
           (Rust core/game_state/mod.rs:1369-1373), not latched. */
        int energy_placed = rb_batch_has_effect_energy_placement(g);
        if (g->n_recently_moved > 0 || energy_placed || g->n_recently_appeared > 0) {
            int local_moved[RB_MAX_RECENTLY_MOVED];
            int n = g->n_recently_moved > RB_MAX_RECENTLY_MOVED ? RB_MAX_RECENTLY_MOVED : g->n_recently_moved;
            for (int i = 0; i < n; i++) local_moved[i] = g->recently_moved[i];
            rb_trigger_auto_abilities_for_player_with_event(g, pl, local_moved, n,
                                                           g->position_change_occurred_this_turn,
                                                           energy_placed);
            rb_clear_movement_tracking(g);
            if (g->queue.has_pending) return processed;
        }
    }
    return processed;
}
