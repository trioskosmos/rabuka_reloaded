#include "rabuka.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef RB_REMOTE
#define RB_REMOTE
#endif

/* Defined in src/core/game_state_abilities.c; folds Rust
   GameState::fire_opponent_cause_watchers_for_move (abilities.rs:1049-1149).
   include/rabuka.h does not export it, so it is declared with the same extern
   pattern already used at src/ability/choice.c:6. */
extern void rb_fire_opponent_cause_watchers_for_move(GameState *g, int moved_card_id,
                                                      int causer_player);

/* src/ability/ability_queue.c:717. include/rabuka.h exports
 * rb_queue_pop_constant_context (rabuka.h:2069) but NOT its push partner, so the
 * same local-extern pattern as above is used rather than editing main's header.
 * Rust's counterpart is AbilityQueue::push_constant_context (queue.rs:466). */
extern void rb_queue_push_constant_context(GameState *g, const char *player_id);

/* src/ability/condition.c: host evaluation with
   ConditionContext::skip_phase_gate = true, the flag every constant-ability
   scan sets (engine/src/core/game_state/modifiers.rs:704, :1632, :2645 and
   ability/util/cost.rs:161). Not surfaced in rabuka.h, so declared locally with
   the same precedent as the two externs above. */
int rb_eval_condition_for_host_skip_phase(const struct GameState *g, int actor,
                                          int host_cid, const Condition *c);

static int16_t saturate_modifier(int64_t value) {
    if (value > INT16_MAX) return INT16_MAX;
    if (value < INT16_MIN) return INT16_MIN;
    return (int16_t)value;
}

/* ── Sparse modifier tables (see include/rabuka.h) ──────────────────────
   Open addressing with linear probing and backward-shift deletion. Keys are
   stored as key+1 (0 = empty), so a zeroed RbMods is already a valid empty
   set of tables. */
static unsigned rb_sparse_hash(int key, unsigned bits) {
    uint32_t x = (uint32_t)(key + 1) * 2654435761u;
    return x >> (32 - bits);
}

static int rb_modmap_index(const RbModMap *m, int key) {
    unsigned mask = RB_MODMAP_CAP - 1;
    unsigned i = rb_sparse_hash(key, RB_MODMAP_BITS);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) return -1;
        if (s == k1) return (int)i;
        i = (i + 1) & mask;
    }
}

RbModifierEntry *rb_modmap_ref(RbModMap *m, int key) {
    if (key < 0 || key >= 32767) return NULL;
    unsigned mask = RB_MODMAP_CAP - 1;
    unsigned i = rb_sparse_hash(key, RB_MODMAP_BITS);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) {
            if (m->n >= RB_MODMAP_CAP - 1) {
                fprintf(stderr, "FATAL: RbModMap full (cap %u, key %d)\n",
                        (unsigned)RB_MODMAP_CAP, key);
                abort();
            }
            m->s[i].k1 = k1;
            m->s[i].e.set = 0;
            m->s[i].e.add = 0;
            m->n++;
            return &m->s[i].e;
        }
        if (s == k1) return &m->s[i].e;
        i = (i + 1) & mask;
    }
}

const RbModifierEntry *rb_modmap_get(const RbModMap *m, int key) {
    if (key < 0 || key >= 32767) return NULL;
    int i = rb_modmap_index(m, key);
    return i < 0 ? NULL : &m->s[i].e;
}

void rb_modmap_clear_key(RbModMap *m, int key) {
    if (key < 0 || key >= 32767) return;
    int idx = rb_modmap_index(m, key);
    if (idx < 0) return;
    unsigned mask = RB_MODMAP_CAP - 1;
    unsigned i = (unsigned)idx;
    for (;;) {
        m->s[i].k1 = 0;
        unsigned j = i;
        for (;;) {
            j = (j + 1) & mask;
            uint16_t k1 = m->s[j].k1;
            if (k1 == 0) { m->n--; return; }
            unsigned home = rb_sparse_hash((int)k1 - 1, RB_MODMAP_BITS);
            if (((j - home) & mask) < ((j - i) & mask)) continue;
            m->s[i] = m->s[j];
            i = j;
            break;
        }
    }
}

void rb_modmap_clear(RbModMap *m) {
    memset(m, 0, sizeof(*m));
}

static int rb_si16_index(const RbSparseI16 *m, int key) {
    unsigned mask = RB_SI16_CAP - 1;
    unsigned i = rb_sparse_hash(key, RB_SI16_BITS);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) return -1;
        if (s == k1) return (int)i;
        i = (i + 1) & mask;
    }
}

int16_t rb_si16_get(const RbSparseI16 *m, int key, int16_t def) {
    if (key < 0 || key >= 32767) return def;
    int i = rb_si16_index(m, key);
    return i < 0 ? def : m->s[i].val;
}

void rb_si16_set(RbSparseI16 *m, int key, int16_t val, int16_t def) {
    if (key < 0 || key >= 32767) return;
    unsigned mask = RB_SI16_CAP - 1;
    unsigned i = rb_sparse_hash(key, RB_SI16_BITS);
    uint16_t k1 = (uint16_t)(key + 1);
    for (;;) {
        uint16_t s = m->s[i].k1;
        if (s == 0) {
            if (val == def) return; /* default is the absent value */
            if (m->n >= RB_SI16_CAP - 1) {
                fprintf(stderr, "FATAL: RbSparseI16 full (cap %u, key %d)\n",
                        (unsigned)RB_SI16_CAP, key);
                abort();
            }
            m->s[i].k1 = k1;
            m->s[i].val = val;
            m->n++;
            return;
        }
        if (s == k1) {
            if (val == def) {
                /* erase with backward shift */
                unsigned hole = i;
                for (;;) {
                    m->s[hole].k1 = 0;
                    unsigned j = hole;
                    for (;;) {
                        j = (j + 1) & mask;
                        uint16_t jk = m->s[j].k1;
                        if (jk == 0) { m->n--; return; }
                        unsigned home = rb_sparse_hash((int)jk - 1, RB_SI16_BITS);
                        if (((j - home) & mask) < ((j - hole) & mask)) continue;
                        m->s[hole] = m->s[j];
                        hole = j;
                        break;
                    }
                }
            }
            m->s[i].val = val;
            return;
        }
        i = (i + 1) & mask;
    }
}

void rb_si16_add(RbSparseI16 *m, int key, int delta, int16_t def) {
    int v = (int)rb_si16_get(m, key, def) + delta;
    rb_si16_set(m, key, saturate_modifier(v), def);
}

void rb_si16_clear_key(RbSparseI16 *m, int key) {
    if (key < 0 || key >= 32767) return;
    int idx = rb_si16_index(m, key);
    if (idx < 0) return;
    unsigned mask = RB_SI16_CAP - 1;
    unsigned i = (unsigned)idx;
    for (;;) {
        m->s[i].k1 = 0;
        unsigned j = i;
        for (;;) {
            j = (j + 1) & mask;
            uint16_t k1 = m->s[j].k1;
            if (k1 == 0) { m->n--; return; }
            unsigned home = rb_sparse_hash((int)k1 - 1, RB_SI16_BITS);
            if (((j - home) & mask) < ((j - i) & mask)) continue;
            m->s[i] = m->s[j];
            i = j;
            break;
        }
    }
}

void rb_si16_clear(RbSparseI16 *m) {
    memset(m, 0, sizeof(*m));
}

void rb_mods_init(RbMods *m) {
    /* Sparse tables are empty when zeroed (slot.k1 == 0) and per-map defaults
       (-1 for heart_copy / heart_multiplier / blade_type / heart_color_override,
       2 for heart_multiplier_amt) are supplied by rb_si16_get, so a zeroed
       RbMods is already the initialized state. */
    memset(m, 0, sizeof(*m));
    m->last_recolour_target_card = -1;
    m->n_trace = 0;
    m->p1_constant_total_score_bonus = 0;
    m->p2_constant_total_score_bonus = 0;
    m->p1_success_zone_score_ref_bonus = 0;
    m->p2_success_zone_score_ref_bonus = 0;
}

void rb_mods_clear_card(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    if (getenv("RB_YELL_DEBUG")) {
        const RbModifierEntry *h6 = rb_modmap_get(&m->heart, rb_modkey2(cid, 6));
        if (h6 && h6->add)
            fprintf(stderr, "[MODS_CLEAR_CARD] cid=%d h6=%d\n", cid, (int)h6->add);
    }
    rb_modmap_clear_key(&m->blade, cid);
    for (int c = 0; c < 8; c++) {
        rb_modmap_clear_key(&m->heart, rb_modkey2(cid, c));
        rb_modmap_clear_key(&m->need_heart, rb_modkey2(cid, c));
        rb_si16_clear_key(&m->constant_heart, rb_modkey2(cid, c));
    }
    rb_modmap_clear_key(&m->score, cid);
    rb_modmap_clear_key(&m->cost, cid);
    rb_mods_orientation_set(m, cid, 0);
    rb_mods_delayed_set(m, cid, 0);
    rb_si16_clear_key(&m->constant_blade, cid);
    rb_si16_clear_key(&m->constant_score, cid);
    rb_si16_clear_key(&m->constant_cost, cid);
    rb_si16_clear_key(&m->heart_copy, cid);
    rb_si16_clear_key(&m->heart_multiplier, cid);
    rb_si16_clear_key(&m->heart_multiplier_amt, cid);
    rb_si16_clear_key(&m->blade_type, cid);
    rb_si16_clear_key(&m->heart_color_override, cid);
}

/* ── blade ── */
/* Rule 2.8: ブレード is the icon count a member reveals during yell (8.3.11).
   Rule 9.9.1.4→9.9.1.5: a set override is applied before additive deltas, so
   an entry's total is set + additive (stats_pipeline.rs:85). */
int rb_mods_get_blade(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    const RbModifierEntry *e = rb_modmap_get(&m->blade, cid);
    return e ? rb_modifier_total_entry(e) : 0;
}
void rb_mods_add_blade(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->blade, cid);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add + delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->blade, cid);
}
void rb_mods_set_blade(RbMods *m, int cid, int v) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->blade, cid);
    if (!e) return;
    e->set = saturate_modifier(v);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->blade, cid);
}

/* ── heart (color 0..7) ── */
/* Rule 2.9: ハート is the heart count a player gains, summed as ライブ所有
   ハート (8.3.15) and checked against each live card's 必要ハート (8.3.16.1).
   Rule 9.9.1.5: additive heart modifiers apply after set-type effects
   (9.9.1.4.1 / 9.9.1.5.1 name hearts explicitly). */
static int modmap_total(const RbModMap *map, int key) {
    const RbModifierEntry *e = rb_modmap_get(map, key);
    return e ? rb_modifier_total_entry(e) : 0;
}
int rb_mods_get_heart(RbMods *m, int cid, int color) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    if (color < 0 || color >= 8) return 0;
    /* Mirrors Rust GameModifiers::get_heart_modifier: Heart00 (index 0, the
       "colorless"/wildcard heart) is added to every color query EXCEPT when
       querying Heart00 itself (game_modifiers.rs:1103-1113) — adding it for
       color == 0 double-counts a colourless buff in ALL_COLORS loops. */
    int v = modmap_total(&m->heart, rb_modkey2(cid, color));
    if (color != RB_HEART_PINK)
        v += modmap_total(&m->heart, rb_modkey2(cid, RB_HEART_PINK));
    return v;
}
void rb_mods_add_heart(RbMods *m, int cid, int color, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    int key = rb_modkey2(cid, color);
    RbModifierEntry *e = rb_modmap_ref(&m->heart, key);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add + delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->heart, key);
}

/* ── need_heart ── */
/* Rule 2.11: 必要ハート is the number of hearts required to make the live
   succeed; 8.3.16.1 compares it against ライブ所有ハート and 2.11.3 defines
   when a set of hearts satisfies it. */
int rb_mods_get_need_heart(RbMods *m, int cid, int color) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return 0;
    return modmap_total(&m->need_heart, rb_modkey2(cid, color));
}
void rb_mods_add_need_heart(RbMods *m, int cid, int color, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    int key = rb_modkey2(cid, color);
    RbModifierEntry *e = rb_modmap_ref(&m->need_heart, key);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add + delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->need_heart, key);
}
void rb_mods_set_need_heart(RbMods *m, int cid, int color, int value) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    int key = rb_modkey2(cid, color);
    RbModifierEntry *e = rb_modmap_ref(&m->need_heart, key);
    if (!e) return;
    e->set = saturate_modifier(value);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->need_heart, key);
}

/* ── score ── */
/* Rule 2.10: スコア is the value a live card yields when the live succeeds. */
int rb_mods_get_score(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return modmap_total(&m->score, cid);
}
void rb_mods_add_score(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->score, cid);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add + delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->score, cid);
}
void rb_mods_set_score(RbMods *m, int cid, int value) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->score, cid);
    if (!e) return;
    e->set = saturate_modifier(value);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->score, cid);
}

/* ── cost ── */
/* Rule 2.6: コスト is what a member card costs to play; 9.6.2.3 determines
   the cost and pays it, applying cost-increasing/decreasing effects at
   9.6.2.3.2. */
int rb_mods_get_cost(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return modmap_total(&m->cost, cid);
}
/* Q326 baton-touch-only discount grant — port of util/cost.rs:313-332
   baton_grant_adjustment (backed by game_state/modifiers.rs:2477-2531
   expected_baton). Computed on demand from the stage/hand 常時 gain_ability
   effects of source_id's controller rather than a persistent HashMap, so
   GameState keeps its pinned 48 824 B size. Only changes the baton discount
   value; never touches mods.cost (so effective_cost stays the real cost). */
static int baton_grant_groups_match(const char *csv, int target_cid) {
    if (!csv || !*csv) return 1; /* Rust: grant.groups.is_empty() => matches */
    const char *p = csv;
    while (*p) {
        while (*p == ',' || *p == ' ') p++;
        if (!*p) break;
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        char gbuf[64];
        if (len >= sizeof(gbuf)) len = sizeof(gbuf) - 1;
        memcpy(gbuf, p, len);
        gbuf[len] = '\0';
        if (gbuf[0] && rb_card_matches_group_str(target_cid, gbuf)) return 1;
        if (!comma) break;
        p = comma + 1;
    }
    return 0;
}

int rb_baton_grant_adjustment(GameState *g, int source_id, int arriver_id) {
    if (!g || source_id < 0 || arriver_id < 0) return 0;
    const char *orient = rb_mods_get_orientation(&g->mods, source_id);
    if (!orient || strcmp(orient, "wait")) return 0;

    int pl = -1;
    for (int s = 0; s < RB_STAGE_SIZE; s++)
        if (g->p[0].stage[s] == source_id) { pl = 0; break; }
    if (pl < 0)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[1].stage[s] == source_id) { pl = 1; break; }
    if (pl < 0) return 0;

    int bonus_found = 0;
    for (int slot = 0; slot < RB_STAGE_SIZE + g->p[pl].hand.n; slot++) {
        int owner_cid = (slot < RB_STAGE_SIZE)
                            ? g->p[pl].stage[slot]
                            : g->p[pl].hand.cards[slot - RB_STAGE_SIZE];
        if (owner_cid < 0) continue;
        int n_ab = rb_card_num_abilities((uint32_t)owner_cid);
        for (int ai = 0; ai < n_ab; ai++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)owner_cid, ai, &ab)) continue;
            int ok = rb_ability_has_trigger(&ab, RB_TK_CONSTANT) &&
                     !rb_ability_is_invalidated(g, owner_cid, "常時") && ab.effect &&
                     rb_effect_action_type(ab.effect) == RB_ACTION_GAIN_ABILITY &&
                     ab.effect->gained_effect &&
                     rb_effect_action_type(ab.effect->gained_effect) == RB_ACTION_PLAY_BATON_TOUCH;
            if (ok && ab.effect->has_condition && ab.effect->condition)
                ok = rb_eval_condition_for_host_skip_phase(g, pl, owner_cid,
                                                          ab.effect->condition) != 0;
            if (ok) {
                const AbilityEffect *ge = ab.effect->gained_effect;
                const char *bonus_s = NULL, *groups_s = NULL;
                if (rb_effect_has_extra(ge, "baton_discount_bonus"))
                    bonus_s = rb_effect_extra(ge, "baton_discount_bonus");
                if (rb_effect_has_extra(ge, "group_names"))
                    groups_s = rb_effect_extra(ge, "group_names");
                if (bonus_s && baton_grant_groups_match(groups_s, source_id)) {
                    bonus_found = atoi(bonus_s);
                    if (!groups_s || !*groups_s || baton_grant_groups_match(groups_s, arriver_id)) {
                        rb_free_ability(&ab);
                        return bonus_found;
                    }
                }
            }
            rb_free_ability(&ab);
        }
    }
    return 0;
}

void rb_mods_add_cost(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->cost, cid);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add + delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->cost, cid);
}
void rb_mods_set_cost(RbMods *m, int cid, int value) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->cost, cid);
    if (!e) return;
    e->set = saturate_modifier(value);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->cost, cid);
}

/* ── orientation ── */
/* Rule 4.3.2: a card's orientation is exactly one of アクティブ状態 or
   ウェイト状態. */
const char *rb_mods_get_orientation(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return NULL;
    int o = rb_mods_orientation_get(m, cid);
    if (o == 1) return "active";
    if (o == 2) return "wait";
    return NULL;
}
void rb_mods_set_orientation(RbMods *m, int cid, const char *s) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || !s) return;
    if (!strcmp(s, "active")) rb_mods_orientation_set(m, cid, 1);
    else if (!strcmp(s, "wait")) rb_mods_orientation_set(m, cid, 2);
}

/* ── delayed cannot_active ── */
/* Rule 1.3.3: a prohibition effect always wins over the action it forbids, so
   a card under a delayed cannot-active prohibition stays wait even though
   7.4.1 would set it active in the Active phase. */
int rb_mods_is_delayed_cannot_active(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    return rb_mods_delayed_get(m, cid) > 0;
}
void rb_mods_add_delayed_cannot_active(RbMods *m, int cid, uint8_t turns) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    if (turns > 3) turns = 3;   /* the field is 2 bits; production passes 1 */
    int cur = rb_mods_delayed_get(m, cid);
    if ((int)turns > cur) rb_mods_delayed_set(m, cid, turns);
}
void rb_mods_tick_delayed_for(RbMods *m, const int *owned, int n_owned) {
    /* build a quick set of owned ids for this tick */
    for (int cid = 0; cid < RB_MAX_CARD_IDS; cid++) {
        int v = rb_mods_delayed_get(m, cid);
        if (v == 0) continue;
        int is_owned = 0;
        for (int i = 0; i < n_owned; i++) if (owned[i] == cid) { is_owned = 1; break; }
        if (!is_owned) continue;
        rb_mods_delayed_set(m, cid, v - 1);
    }
}

/* ── set-override getters (mirror get_*_set_modifier / get_cost_modifier_set) ──
   A "set" override is an absolute value that replaces the base value entirely
   (Rust returns Some(set) only when set != 0). The C RbModifierEntry keeps the
   set field separately so the engine can read it directly. */
/* Rule 9.9.1.4: a set override fixes the value; 9.9.1.4.1 explicitly includes
   setting the number of hearts or blades. */
int rb_mods_get_blade_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    const RbModifierEntry *e = rb_modmap_get(&m->blade, cid);
    return e ? e->set : 0;
}
void rb_mods_clear_blade_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->blade, cid);
    if (!e) return;
    e->set = 0;
    if (e->add == 0) rb_modmap_clear_key(&m->blade, cid);
}
int rb_mods_get_score_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    const RbModifierEntry *e = rb_modmap_get(&m->score, cid);
    return e ? e->set : 0;
}
void rb_mods_clear_score_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->score, cid);
    if (!e) return;
    e->set = 0;
    if (e->add == 0) rb_modmap_clear_key(&m->score, cid);
}
int rb_mods_get_cost_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return 0;
    const RbModifierEntry *e = rb_modmap_get(&m->cost, cid);
    return e ? e->set : 0;   /* Rust get_cost_modifier_set filters set==0 -> None */
}
void rb_mods_clear_cost_set(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    RbModifierEntry *e = rb_modmap_ref(&m->cost, cid);
    if (!e) return;
    e->set = 0;
    if (e->add == 0) rb_modmap_clear_key(&m->cost, cid);
}

/* ── remove (mirror remove_*_modifier: saturating subtract of a previously added delta) ── */
void rb_mods_remove_blade(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    const RbModifierEntry *ce = rb_modmap_get(&m->blade, cid);
    if (!ce || (ce->add == 0 && ce->set == 0)) return;
    RbModifierEntry *e = rb_modmap_ref(&m->blade, cid);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add - delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->blade, cid);
}
void rb_mods_remove_heart(RbMods *m, int cid, int color, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    int key = rb_modkey2(cid, color);
    const RbModifierEntry *ce = rb_modmap_get(&m->heart, key);
    if (!ce || (ce->add == 0 && ce->set == 0)) return;
    RbModifierEntry *e = rb_modmap_ref(&m->heart, key);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add - delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->heart, key);
}
/* E15 — DELETED. `rb_mods_remove_need_heart` had NO Rust twin and ZERO callers
   tree-wide. Rust reverses a need-heart delta by adding its NEGATION in
   game_state/modifiers.rs:607-610 (the global-need-heart withdrawal arm). */
void rb_mods_remove_score(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    const RbModifierEntry *ce = rb_modmap_get(&m->score, cid);
    if (!ce || (ce->add == 0 && ce->set == 0)) return;
    RbModifierEntry *e = rb_modmap_ref(&m->score, cid);
    if (!e) return;
    e->add = saturate_modifier((int64_t)e->add - delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->score, cid);
}
void rb_mods_remove_cost(RbMods *m, int cid, int delta) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    const RbModifierEntry *ce = rb_modmap_get(&m->cost, cid);
    if (!ce || (ce->add == 0 && ce->set == 0)) return;
    RbModifierEntry *e = rb_modmap_ref(&m->cost, cid);
    if (!e) return;
    /* game_modifiers.rs:548-555 — the subtract is NOT clamped at zero: a
       negative additive is a legitimate reachable state. */
    e->add = saturate_modifier((int64_t)e->add - delta);
    if (e->add == 0 && e->set == 0) rb_modmap_clear_key(&m->cost, cid);
}

/* Rule 9.9.1.4: 「元々持つハートはNになる」 is a set-type effect that replaces
   the original hearts (stats_pipeline.rs:13 documents the same layer). */
/* QA Q195: after an original-value SET, additive modifiers still apply on
   top (set first, then add). */
void rb_mods_set_heart_override(RbMods *m, int cid, int color, int count) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    fprintf(stderr, "[HOVR_SET] cid=%d color=%d count=%d\n", cid, color, count);
    rb_si16_set(&m->heart_color_override, cid, (int16_t)color, -1);
    rb_si16_set(&m->heart_override_count, cid, (int16_t)rb_saturate_u8(count), 0);
}
void rb_mods_remove_heart_override(RbMods *m, int cid) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    rb_si16_set(&m->heart_color_override, cid, -1, -1);
    rb_si16_set(&m->heart_override_count, cid, 0, 0);
}
int rb_mods_get_heart_override(RbMods *m, int cid, int *out_count) {
    if (!m || cid < 0 || cid >= RB_MAX_CARD_IDS) return -1;
    int color = rb_si16_get(&m->heart_color_override, cid, -1);
    if (color < 0) return -1;
    if (out_count) *out_count = rb_si16_get(&m->heart_override_count, cid, 0);
    return color;
}

/* ── heart_copy (mirror set_heart_copy / get_heart_copy) ── */
/* Rule 9.9.1.3: heart_copy re-defines the base hearts, which stats_pipeline.rs
   :11 classes as the 9.9.1.3 layer. */
void rb_mods_set_heart_copy(RbMods *m, int target_cid, int source_cid) {
    if (target_cid < 0 || target_cid >= RB_MAX_CARD_IDS) return;
    rb_si16_set(&m->heart_copy, target_cid, (int16_t)source_cid, -1);
}
int rb_mods_get_heart_copy(RbMods *m, int target_cid) {
    if (target_cid < 0 || target_cid >= RB_MAX_CARD_IDS) return -1;
    return rb_si16_get(&m->heart_copy, target_cid, -1);
}

/* ── blade_type (mirror set_blade_type_modifier / clear_blade_type_modifier) ── */
void rb_mods_set_blade_type(RbMods *m, int cid, int color) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    rb_si16_set(&m->blade_type, cid, (int16_t)color, -1);
}
void rb_mods_clear_blade_type(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    rb_si16_set(&m->blade_type, cid, -1, -1);
}
int rb_mods_get_blade_type(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return -1;
    return rb_si16_get(&m->blade_type, cid, -1);
}

/* ── heart_color_multiplier (mirror heart_color_multiplier map) ── */
void rb_mods_set_heart_color_multiplier(RbMods *m, int cid, int color) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    rb_si16_set(&m->heart_multiplier, cid, (int16_t)color, -1);
}
int rb_mods_get_heart_color_multiplier(RbMods *m, int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return -1;
    return rb_si16_get(&m->heart_multiplier, cid, -1);
}

/* ── snapshot trace ring (mirror GameState::ability_applications) ──
   The ring is the C fold of Rust's `GameState::ability_applications`
   (game_state/mod.rs:227, `SmallVec<[AbilityApplication; 4]>`), which every
   `*_with_trace` modifier helper is handed as `&mut` and every
   `record_ability_application` (mod.rs:1621) pushes into. See the note on
   rb_mods_add_blade_with_trace below for the two writers this file still does
   not have. */
int rb_mods_trace_len(const RbMods *m) { return m->n_trace; }

void rb_mods_trace_push(RbMods *m, int source_card_id, const char *ability_text,
                        int effect_type, int target_card_id, int heart_color, int amount) {
    if (m->n_trace >= RB_MODS_TRACE_CAP) {
        /* compact_state behaviour: drop the oldest entry when full. */
        memmove(&m->trace[0], &m->trace[1], (size_t)(RB_MODS_TRACE_CAP - 1) * sizeof(RbAbilityTraceEntry));
        m->n_trace = RB_MODS_TRACE_CAP - 1;
    }
    RbAbilityTraceEntry *e = &m->trace[m->n_trace++];
    e->source_card_id = (int16_t)source_card_id;
    e->target_card_id = (int16_t)target_card_id;
    e->amount = saturate_modifier(amount);
    e->effect_type = (int8_t)effect_type;
    e->heart_color = (int8_t)(heart_color < 0 ? -1 : heart_color);
#if RB_MODS_TRACE_TEXT > 0
    memset(e->ability_text, 0, RB_MODS_TRACE_TEXT);
    if (ability_text) {
        int n = 0;
        while (ability_text[n] && n < RB_MODS_TRACE_TEXT - 1) { e->ability_text[n] = ability_text[n]; n++; }
        /* Torn-UTF-8 fix. Rust stores this text in a `String`
         * (engine/src/core/game_modifiers.rs:155, `BonusSource.ability_text`),
         * and a Rust `String` is whole AND always well-formed: it can be
         * neither shortened nor cut mid-character. The byte loop above could do
         * both, and the mid-character half is a real defect rather than a
         * length shortfall, because it leaves the buffer holding bytes that are
         * not a character at all.
         *
         * Measured over the whole corpus with the engine's own decoder
         * (2103 abilities that carry effect text, max 555 bytes at cardid
         * 1182): 1180 of those texts are longer than the 127 usable bytes, and
         * 618 of the cuts landed INSIDE a UTF-8 sequence. So this was live, not
         * latent.
         *
         * If the first byte we did NOT copy is a continuation byte (10xxxxxx),
         * the character straddling the cut is incomplete, so walk back to its
         * lead byte and drop the whole character. The stored text is then a
         * prefix of the original made of complete characters.
         *
         * The test reads the SOURCE at index n, NOT e->ability_text[n]: the
         * copy loop above wrote indices 0..n-1 only, so the destination slot at
         * n is still the memset zero, and testing it would never observe a
         * continuation byte and would never back up.
         *
         * MEASURED EFFECT: parity_sequential ^FAIL: lines 141 -> 127 under the
         * concurrent choice.c state, counterfactual-verified by deleting only
         * the two lines below and rebuilding. The per-case count is unchanged,
         * so this removes assertion noise inside already-failing cases rather
         * than turning a red case green.
         *
         * RESIDUAL LENGTH DIVERGENCE, NOT FIXED HERE -- BLOCKED-ON:
         * include/rabuka.h. Rust keeps all 555 bytes; the C can keep only 127.
         * Closing that needs the field widened, which is a rabuka.h edit and
         * rabuka.h is not this file's. The exact declaration is in the report.
         * Until then the C trace ring holds a LOSSY PREFIX of Rust's text,
         * which is the pre-existing behaviour; this change only removes the
         * invalid UTF-8 the truncation used to produce.
         * Regression test: tests/test_parity_trace_text_utf8.c. */
        while (n > 0 && ((unsigned char)ability_text[n] & 0xC0) == 0x80) n--;
        e->ability_text[n] = '\0';
    }
#endif
}

/* ⛔ WIRE REQUIRED IN src/ability/effects/misc.c — NOT THIS FILE.
   E13. These two ARE faithful ports and they are the ring's only missing writers.

   ⚠ CORRECTION TO A MEASUREMENT THAT WAS WRONG. The reconciliation recorded
   "blade half wired: rb_mods_add_blade_with_trace def modifiers.c:395, called
   :371". Line 371 is INSIDE THIS COMMENT BLOCK — it is the illustrative
   `grant_blade` body the comment shows the reader how to write, not a call.
   Measured 2026-10-03 over the whole tree:
     rb_mods_add_blade_with_trace — 0 production callers (the only other hits are
       this file's comment at :318 and the definition at :395)
     rb_mods_add_heart_with_trace — 0 production callers; reachable only from
       tests/test_parity_per_card2.c:1631 / :1633, which use it to hand a
       fixture a labelled heart bonus
   So BOTH halves of E13 are unwired, not one.

   Rust call sites (all in ability/effects/resource.rs, all passing
   `&mut gs.ability_applications` as the trace and `gs.activating_card
   .unwrap_or(-1)` — NOT the target — as the source):

     :205  grant_heart_distribution  (resource.rs:192-214)
             gs.mods.add_heart_modifier_with_trace(
                 card_id, color, dist_amount,
                 &mut gs.ability_applications,
                 gs.activating_card.unwrap_or(-1), effect_text);
     :218  grant_blade              (resource.rs:217-225)
             gs.mods.add_blade_modifier_with_trace(
                 card_id, amount, &mut gs.ability_applications,
                 gs.activating_card.unwrap_or(-1), &effect.text);
     :326  BP6 distinct-colour heart per discarded card
             source = gs.activating_card.unwrap_or(-1), amount = 1
     :653  gain_heart per base-heart colour
             source = TARGET card (target_id), NOT activating_card
     :721  gain_heart(All)
             source = card_id, colour = HeartColor::All

   The C counterparts are misc.c:218 `grant_blade` and misc.c:224
   `grant_heart_distribution`, which call the UNTRACED
   rb_mods_add_blade / rb_mods_add_heart. Exact change, in misc.c:

     static void grant_blade(GameState *g, int card_id, int amount) {
         if(card_id < 0) return;
         rb_mods_add_blade_with_trace(&g->mods, card_id, amount,
                                      g->activating_card, effect_text);
     }

   ...and the same swap in grant_heart_distribution's loop. That requires
   THREADING THE ABILITY TEXT down: Rust's grant_blade takes
   `effect: &AbilityEffect` and grant_heart_distribution takes `effect_text:
   &str`, while the C versions take neither. Callers to widen are misc.c:551,
   :558, :562, :571, :792 (grant_blade) and :238 (grant_heart_distribution,
   itself fed by apply_heart_to_card, whose Rust twin
   resource.rs:228 `apply_heart_to_card` likewise carries the effect).

   The two :653 / :721 sites have no C counterpart function at all — they are
   inside gain_heart's per-colour loop, which the C does not have; that is a
   separate gap in misc.c, not a wiring problem here.

Consequence while unwired: `mods.trace` receives score/cost/need-heart
    applications (5 live rb_mods_trace_push sites in game_state_core.c,
    rules.c and score.c) but NO blade or heart application, so any consumer
    filtering on RB_EFFECT_BLADE_BONUS / RB_EFFECT_HEART_BONUS sees nothing.
    rb_mods_trace_len (below) is reachable and correct; it is only the blade and
    heart effect_types that are missing. That does NOT affect
    test_condition_evaluation.c's snapshot_has_score_source, which skips
    everything that is not a score effect_type.

    ⛔ BLOCKED-ON: src/ability/effects/misc.c — widen `grant_blade`
    (misc.c:218) and `grant_heart_distribution` (misc.c:224) to take the ability
    text, then call the two *_with_trace twins. That is F3, and F3 needs the
    five grant_blade call sites (misc.c:551, :558, :562, :571, :792) plus
    misc.c:238 (grant_heart_distribution, fed by apply_heart_to_card) widened.
    misc.c is cluster C's and cluster F's; it is not this file's. */
void rb_mods_add_blade_with_trace(RbMods *m, int cid, int delta,
                                  int source_card_id, const char *ability_text) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return;
    rb_mods_add_blade(m, cid, delta);
    rb_mods_trace_push(m, source_card_id, ability_text, RB_EFFECT_BLADE_BONUS, cid, -1, delta);
}

/* Same story as rb_mods_add_blade_with_trace above: faithful, and reachable
   only from tests (test_parity_per_card2.c:1615/:1617 use it to hand a test
   fixture a heart bonus with an attribution label). Production wiring is the
   misc.c change described above. */
void rb_mods_add_heart_with_trace(RbMods *m, int cid, int color, int delta,
                                  int source_card_id, const char *ability_text) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS || color < 0 || color >= 8) return;
    rb_mods_add_heart(m, cid, color, delta);
    rb_mods_trace_push(m, source_card_id, ability_text, RB_EFFECT_HEART_BONUS, cid, color, delta);
}

/* ───────────────────────────── total (game_modifiers.rs) ─────────────────────────────
    Mirror ModifierEntry::total (game_modifiers.rs:138-140) — the ONE definition
    of what a modifier entry means:

        #[inline]
        pub fn total(&self) -> i16 { self.set.saturating_add(self.additive) }

    `set` (absolute override) is the base; additive deltas stack on top.

    THE SINGLE LIVE DEFINITION. This function used to be dead: the six
    getters above called the `static inline rb_modifier_total` in
    include/rabuka.h:199 instead, so the C carried two definitions of one Rust
    method and the ported one had zero callers. They now all route here, which
    is Rust's shape (one `total`, called from everywhere). rabuka.h:199 is not
    this file's — core/stats_pipeline.c still calls the inline, and the two are
    arithmetically identical, so this is de-duplication, not a behaviour
    change. Saturating vs wrapping is likewise moot: both fields are i16 and
    both are summed in C `int`, which cannot overflow. */
/* Rule 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application order:
   printed base → set-to-value → add/subtract (filter.rs:270-271), so `total`
   is set + additive. */
int rb_modifier_total_entry(const RbModifierEntry *e) {
    if (!e) return 0;
    return (int)e->set + (int)e->add;
}

/* -- record_card_appearance --
   Mirror modifiers.rs:1377-1388 (GameState::record_card_appearance). Rust
   appends to three structures:
     cards_appeared_this_turn -> g->cards_appeared_this_turn[]  (deduped)
     recently_appeared_cards  -> g->recently_appeared[]         (deduped)
     card_appearance_source   -> g->card_appearance_source[]    (NOT deduped)
   The third list is pushed unconditionally and the reader takes the FIRST
   entry for a card, so a source is kept even for a card that already appeared
   this turn; that ordering is what makes the 控え室から登場 gate decidable.
   `source` is an RbZone value; a negative value stands for Rust's empty source
   string and records nothing. */
void rb_record_card_appearance(GameState *g, int card_id, int source) {
    if (!g || card_id < 0) return;
    int found = 0;
    for (int i = 0; i < g->n_cards_appeared_this_turn; i++) {
        if (g->cards_appeared_this_turn[i] == card_id) { found = 1; break; }
    }
    if (!found && g->n_cards_appeared_this_turn < 64) {
        g->cards_appeared_this_turn[g->n_cards_appeared_this_turn++] = card_id;
    }
    int in_recent = 0;
    for (int i = 0; i < g->n_recently_appeared; i++) {
        if (g->recently_appeared[i] == card_id) { in_recent = 1; break; }
    }
    if (!in_recent && g->n_recently_appeared < RB_MAX_RECENTLY_MOVED) {
        g->recently_appeared[g->n_recently_appeared++] = card_id;
    }
    if (source >= 0 && g->n_card_appearance_source <
                       (int)(sizeof(g->card_appearance_source_card) /
                             sizeof(g->card_appearance_source_card[0]))) {
        g->card_appearance_source_card[g->n_card_appearance_source] = card_id;
        g->card_appearance_source_zone[g->n_card_appearance_source] = (uint8_t)source;
        g->n_card_appearance_source++;
    }
}

/* -- get_card_appearance_source --
   Mirror modifiers.rs:1394-1399 (GameState::get_card_appearance_source):
   `find(|(k, _)| k == &card_id).map(|(_, v)| v.as_str())` — the FIRST entry
   wins and a card with no entry yields None. */
int rb_get_card_appearance_source(const GameState *g, int card_id, RbZone *out) {
    if (!g || card_id < 0) return 0;
    for (int i = 0; i < g->n_card_appearance_source; i++) {
        if (g->card_appearance_source_card[i] == card_id) {
            if (out) *out = (RbZone)g->card_appearance_source_zone[i];
            return 1;
        }
    }
    return 0;
}

/* RbZone (the movement-side enum) -> RbZoneId (the compact wire enum), so a
   recorded debut zone can be fed to the same source-string resolver the rest
   of the engine uses. */
static RbZoneId appearance_source_zone_id(RbZone z) {
    switch (z) {
        case RB_ZONE_HAND:       return RB_ZONEID_HAND;
        case RB_ZONE_DECK:       return RB_ZONEID_DECK;
        case RB_ZONE_STAGE:      return RB_ZONEID_STAGE;
        case RB_ZONE_DISCARD:    return RB_ZONEID_DISCARD;
        case RB_ZONE_ENERGY:     return RB_ZONEID_ENERGY;
        case RB_ZONE_LIVE:       return RB_ZONEID_LIVE_CARD_ZONE;
        case RB_ZONE_SUCCESS:    return RB_ZONEID_SUCCESS_LIVE_ZONE;
        case RB_ZONE_RESOLUTION: return RB_ZONEID_RESOLUTION;
    }
    return RB_ZONEID_UNKNOWN;
}

/* RbZoneId (the compact wire enum) -> RbZone (the movement-side enum): the
   INVERSE of appearance_source_zone_id, and the only such inverse in the tree.
   Exported because the effect-driven placement sites need it.

   Why it is needed: Rust records the debut source as a WIRE STRING taken
   straight off the effect —
     ability/effects/move/mod.rs:2537-2538
       `let source = self.in_flight.spawn_context.source.as_deref().unwrap_or("")`
   — and hands that string to record_card_appearance, which stores it verbatim
   (modifiers.rs:1638-1641). The C port stores an RbZone instead, so an
   effect-driven placement that only has a zone NAME must be translated here
   before it reaches rb_record_card_appearance.

   Rust's "no source" case is that EMPTY string, guarded by
   `if !source.is_empty()`. The C spells the same thing as a NEGATIVE RbZone
   (rb_record_card_appearance's `source >= 0` guard, modifiers.c:340), so
   every zone id with no RbZone counterpart — and RB_ZONEID_UNKNOWN itself —
   returns -1 here. That is the WHOLE rule now: this function refuses every
   wire zone that RbZone cannot name, instead of folding it onto a neighbour.

   ── Why "refuse" and not "fold" ────────────────────────────────────────────
   The three still-collapsing rows this used to carry were all silent
   MIS-PLACEMENTS, not simplifications, because the fold is lossy in BOTH
   directions once it is read back. rb_get_card_appearance_source hands an
   RbZone to rb_appearance_source_matches, which converts it back to a
   RbZoneId (appearance_source_zone_id, above) and asks
   rb_zone_matches_source — a faithful port of Rust's
   `ZoneId::matches_source` (core/types.rs:914-922), which is EXACT for
   everything except the documented deck / discard widenings. A folded row
   therefore produces a wrong answer for the specific source AND for the
   zone it was folded onto, where Rust's verbatim string comparison
   (condition/card.rs:3000 `get_card_appearance_source(cid) == Some(expected)`)
   produces the opposite answer in each case:

     energy_deck -> RB_ZONE_ENERGY
       the energy DECK is the card POOL (RbPlayer::energy_deck, drawn from by
       rb_energy_deck_draw); the energy ZONE is where energy cards are PLAYED
       (RbPlayer::energy, filled by rb_energy_add_card). Folding the pool
       onto the zone puts an energy-deck card in the wrong bag with no error.
       Read back, a 「登場元がエネルギゾーン」 gate matches a deck debut (Rust:
       no) and a 「登場元がエネルギーデッキ」 gate never can (Rust: yes).
     deck_top / deck_bottom -> RB_ZONE_DECK
       RB_ZONE_DECK is one bag, so the top and the bottom become
       indistinguishable. Read back, 「登場元が山札」 matches a bottom-of-deck
       debut and 「登場元が山札の下」 never does — both inverted from Rust,
       whose matches_source is deliberately asymmetric (a generic `deck`
       matches DECK/DECK_TOP/DECK_BOTTOM, but `deck_top`/`deck_bottom` match
       only themselves).
     deck_top_or_bottom -> RB_ZONE_DECK
       a SELECTOR wire value, not a zone at all.
     success_zone -> RB_ZONE_SUCCESS
       Rust has two distinct variants (enums.rs:102 `Zone::SuccessZone`,
       :104 `Zone::SuccessLiveZone`) and RbZone has one bag for both, so the
       fold makes a success_zone debut answer as success_live_zone.

   engine.c's rb_zone_of_str already applies this same discipline from the
   other direction — it derives its shared rows from rb_zone_id_from_str and
   returns 0 (unresolvable) for RB_ZONEID_DECK_BOTTOM and RB_ZONEID_ENERGY_DECK
   rather than collapsing them (engine.c:137-138). The two tables now agree.

   KEPT, because they are ALIASES and not folds: energy_zone and
   success_live_zone both decode to the SAME RbZoneId as their canonical
   spelling (data.c:918-919's alias table, mirroring Rust
   `ZoneId::from_str`'s `"energy" | "energy_zone"` and
   `"success_live_zone" | "success_live_card_zone"` arms), and waitroom and
   discard are one RbBag on both sides (RbPlayer::discard IS the 控え室;
   `ZoneId::matches_source` folds them in both directions, types.rs:919-920).

   NOTE ON RB_ZONEID_DECK_TOP: engine.c maps it to RB_ZONE_DECK on purpose,
   because that caller's job is the top INSERT (util.rs:2426-2436
   DeckTop inserts at `idx`, default 0 = top) and RB_ZONE_DECK is the
   caller's top insert. This function's job is different — it names the
   zone a card debuted FROM, where the top is a distinguishable answer — so
   it refuses. The same split is why RB_ZONEID_UNDER_MEMBER /
   SAME_AREA / EMPTY_AREA fall to `default: -1` here while engine.c routes
   them to RB_ZONE_STAGE for placement.

   ⛔ ZERO CALLERS, AND IT IS NOT DECLARED IN include/rabuka.h. Both facts are
   real as of this edit: a repo-wide search of engine_c_wip finds the
   identifier only at its own definition below. It is not a phantom — it is
   the ONE honest converter for exactly the call it was written for, and that
   call does not exist yet:

     Rust  ability/effects/move/mod.rs:2582-2583, inside fire_debut_side_effects
             (the "every stage placement goes through here" choke point, :2579):
                 let source = self.in_flight.spawn_context.source.as_deref().unwrap_or("");
                 gs.record_card_appearance(card_id, source);

     C     ability/effects/move.c:2141-2153, rb_move_fire_debut_side_effects —
           the same choke point, called from move.c:2028, :2135, :2213, :2546.
           It DOES NOT call rb_record_card_appearance at all. It hand-rolls
           half of it (:2145-2146, an UNDEDUPED push onto
           g->cards_appeared_this_turn) and then discards the source outright
           with `(void)source;` at :2147. So an effect-driven stage placement
           records NO source at all, and a 「登場元が…」 gate can never be
           answered by one.

   The change, in move.c (NOT this file) — this REPLACES the two hand-rolled
   lines at :2145-2146 and the `(void)source;` at :2147:

       rb_record_card_appearance(g, card_id,
           source && *source
               ? rb_zone_id_to_movement_zone(rb_zone_id_from_str(source))
               : -1);

   `-1` is rb_record_card_appearance's spelling of Rust's empty source string
   (the `source >= 0` guard below), and rb_zone_of_str must NOT be used here:
   it folds DECK_TOP onto RB_ZONE_DECK and UNDER_MEMBER/SAME_AREA onto
   RB_ZONE_STAGE, which is right for a placement destination and wrong for a
   debut source, per the note above. That change also needs the prototype
   added to include/rabuka.h — also not this file's. */
int rb_zone_id_to_movement_zone(RbZoneId zid) {
    switch (zid) {
        case RB_ZONEID_HAND:             return RB_ZONE_HAND;
        case RB_ZONEID_DECK:             return RB_ZONE_DECK;
        case RB_ZONEID_STAGE:            return RB_ZONE_STAGE;
        case RB_ZONEID_DISCARD:
        case RB_ZONEID_WAITROOM:         return RB_ZONE_DISCARD;
        case RB_ZONEID_ENERGY:
        case RB_ZONEID_ENERGY_ZONE:      return RB_ZONE_ENERGY;
        case RB_ZONEID_LIVE_CARD_ZONE:   return RB_ZONE_LIVE;
        case RB_ZONEID_SUCCESS_LIVE_ZONE: return RB_ZONE_SUCCESS;
        case RB_ZONEID_RESOLUTION:       return RB_ZONE_RESOLUTION;
        /* Every zone id below names a bag or a selector that RbZone does not
           have a partner for. See the note above; -1 is the honest failure and
           makes rb_record_card_appearance record no source at all. */
        default:                         return -1;
    }
}

/* -- appearance_source_matches --
   Rust compares the recorded source STRING with the condition's
   `appearance_source` string verbatim
   (condition/card.rs:3000: get_card_appearance_source(cid) == Some(expected)).
   The C port records the RbZone instead, so the comparison goes through
   rb_zone_matches_source — the same resolver the rest of the engine uses to
   turn a wire source string into a zone — which also folds the
   discard/waitroom spellings the Rust wire uses interchangeably. */
int rb_appearance_source_matches(const GameState *g, int card_id, const char *expected_source) {
    if (!expected_source || !*expected_source) return 0;
    /* `non_hand` is an INVERSE SPELLING, not a ZoneId
       (ability/condition/appearance.rs:592-606):
           has_card_appeared_this_turn(cid) && source != Some("hand")
       A member played from the hand ALSO appears -- the hand placements
       record "hand" explicitly -- so it must not satisfy 「手札以外から登場」.
       This used to fall into rb_zone_matches_source as the pseudo-zone
       "non_hand", which rb_zone_id_from_str cannot name (UNKNOWN), so the
       gate only ever matched a card whose source was literally unknown. */
    if (!strcmp(expected_source, "non_hand")) {
        if (!rb_has_card_appeared_this_turn((GameState *)g, card_id)) return 0;
        RbZone z;
        if (!rb_get_card_appearance_source(g, card_id, &z)) return 1;
        return z != RB_ZONE_HAND;
    }
    RbZone z;
    if (!rb_get_card_appearance_source(g, card_id, &z)) return 0;
    return rb_zone_matches_source(appearance_source_zone_id(z), expected_source);
}

/* -- has_card_appeared_this_turn -- */
int rb_has_card_appeared_this_turn(GameState *g, int card_id) {
    if (!g) return 0;
    for (int i = 0; i < g->n_cards_appeared_this_turn; i++)
        if (g->cards_appeared_this_turn[i] == card_id) return 1;
    return 0;
}

/* -- clear_card_appearance_tracking --
   Mirror modifiers.rs:1401-1404 (GameState::clear_card_appearance_tracking):
   Rust clears BOTH cards_appeared_this_turn and card_appearance_source, so a
   debut recorded in an earlier turn cannot satisfy a 控え室から登場 gate
   afterwards. `recently_appeared` is deliberately NOT cleared — that matches
   Rust, which leaves recently_appeared_cards alone here. */
void rb_clear_card_appearance_tracking(GameState *g) {
    if (!g) return;
    g->n_cards_appeared_this_turn = 0;
    g->n_card_appearance_source = 0;
}

/* -- record_baton_touch -- */
/* Rule 9.6.2.3.3.1: reducing a member's cost by putting a member into the
   waitroom is called バトンタッチ; this records the event for the turn. */
void rb_record_baton_touch(GameState *g, int pl, int arriving_card_id) {
    if (!g || pl < 0 || pl >= 2) return;
    if (pl == 0) g->baton_touch_count_p1++;
    else g->baton_touch_count_p2++;
    if (arriving_card_id >= 0 &&
        g->n_baton_touch_arriving_card_ids < 16) {
        g->baton_touch_arriving_card_ids[
            g->n_baton_touch_arriving_card_ids++] = arriving_card_id;
    }
}

/* -- get_baton_touch_count -- */
int rb_get_baton_touch_count(const GameState *g, int pl) {
    if (!g || pl < 0 || pl >= 2) return 0;
    return pl == 0 ? g->baton_touch_count_p1 : g->baton_touch_count_p2;
}

/* -- clear_baton_touch_tracking --
   Mirror modifiers.rs:1425-1433 (GameState::clear_baton_touch_tracking): the
   FULL turn-scoped reset. Reached from rb_reset_keyword_tracking
   (tracking.rs:28-34) on entry to each player's Active phase. The narrower
   PLAY-scoped half is rb_clear_play_scoped_baton_touch (modifiers.rs:1442-1447,
   called at phases.rs:1154) and deliberately does NOT drop the counts or the
   arriving-id list. */
void rb_clear_baton_touch_tracking(GameState *g) {
    if (!g) return;
    g->baton_touch_count_p1 = 0;
    g->baton_touch_count_p2 = 0;
    g->n_baton_touch_arriving_card_ids = 0;
    g->baton_touch_zero_cost = 0;
    g->baton_touch_replaced_member_cost = -1;
    g->baton_touch_replaced_member_id = -1;
    g->baton_touch_arriving_card_id = -1;
}

/* -- batch_has_effect_energy_placement --
   Mirror GameState::last_energy_placed_by_effect (core/game_state/mod.rs:1369-1373):

       self.batch_movements().iter().any(|m|
           (m.dest_zone == "energy" || m.dest_zone == "energy_zone"
            || m.dest_zone == "under_member") && m.effect_only)

   The C field `last_energy_placed_by_effect` (rabuka.h:1896) had ZERO
   writers, so every energy_placed watcher scan read a permanent 0. Rust does
   not latch a field either: the predicate is DERIVED from the current movement
   batch every time it is asked. Deriving it here keeps that shape, and it also
   sees batch entries written directly by tests (parity_jidou_watch2's
   push_event), which a writer inside rb_record_card_movement could not. */
int rb_batch_has_effect_energy_placement(const GameState *g) {
    if (!g) return 0;
    for (int i = 0; i < g->n_batch_movements; i++) {
        const RbBatchMovement *m = &g->batch_movements[i];
        if (!m->effect_only) continue;
        if (m->dest_zone == RB_ZONEID_ENERGY ||
            m->dest_zone == RB_ZONEID_ENERGY_ZONE ||
            m->dest_zone == RB_ZONEID_UNDER_MEMBER)
            return 1;
    }
    return 0;
}

/* -- record_card_movement -- */
/* Rule 4.1.4: a card that moves between areas is a new card in the
   destination area (member area -> member area and live zone -> live zone
   excepted); this records the move for the batch/turn logs. */
void rb_record_card_movement(GameState *g, int card_id, int from_zone, int to_zone, int causer, int target) {
    if (!g || card_id < 0 || card_id >= RB_MAX_CARD_IDS) return;
    rb_moved_this_turn_set(g, card_id);
    /* Rust builds ONE `MovementEvent` and clones it into batch_movements,
       turn_movements and (for an area move) turn_area_movements
       (modifiers.rs:1918-1956). One local, three readers — so the area-move
       arm below cannot be handed a stale tail entry when batch_movements is
       already at its 16-slot cap. */
    RbBatchMovement event;
    event.moved_card_id = card_id;
    event.source_zone = from_zone;
    event.dest_zone = to_zone;
    event.cause_player_id = causer;
    /* E16 WRITER. `cause_card_id` (rabuka.h:1440) had ZERO writers tree-wide, so
       the struct above — a stack local — carried WHATEVER WAS IN THAT STACK SLOT
       into g->batch_movements and g->turn_area_movements. That is an
       uninitialised read, not a missing feature, and it is the reason
       `eval_group`'s temporal this_turn arm could not be ported: Rust
       (condition/card.rs:1646-1654) tests
           m.cause_card_id.is_some_and(|cause_cid| groups.iter().any(|g|
               card_matches_group_str(card_db, cause_cid, Some(g))))
       on the turn_area_movements entry, and the C had no value to test.

       The value is `self.activating_card`, exactly as Rust's two push sites pass
       it: modifiers.rs:1843/1851 (record_stage_position_swap) and modifiers.rs
       :1943 (push_movement_event's own cause_card_id argument, which
       record_card_movement is the C fold of). C convention for "no activating
       card" is a negative value (8 call sites test `activating_card >= 0`).

       NOT a regression risk: the field had no reader either, so nothing could
       observe the old garbage. */
    event.cause_card_id = g->activating_card;
    event.effect_only = target;
    if (getenv("RB_MOVE_DEBUG") && from_zone == RB_ZONEID_STAGE && to_zone == RB_ZONEID_STAGE) {
        int cur = rb_queue_current_entry(g);
        int cur_cid = (cur >= 0 && cur < g->queue.n_entries) ? g->queue.entries[cur].card_id : -2;
        fprintf(stderr, "[MOVE_REC] cid=%d act=%d cur=%d entry_cid=%d eff=%d res_host=%d res_act=%d actor=%d\n",
                card_id, g->activating_card, cur, cur_cid, target,
                g->queue.resume_host, g->queue.resume_active, g->queue.actor);
    }
    if (g->n_batch_movements < (int)(sizeof(g->batch_movements) / sizeof(g->batch_movements[0])))
        g->batch_movements[g->n_batch_movements++] = event;
    /* modifiers.rs:3195: self.turn_movements.push(event.clone()) -- the
       turn-wide typed log (cleared only at clear_card_movement_tracking).
       Bounded sliding window drops the oldest on overflow, matching the
       oldest-first scan Rust performs. */
    if (g->n_turn_movements < RB_MAX_TURN_MOVEMENTS) {
        g->turn_movements[g->n_turn_movements++] = event;
    } else {
        memmove(g->turn_movements, g->turn_movements + 1,
                (RB_MAX_TURN_MOVEMENTS - 1) * sizeof(g->turn_movements[0]));
        g->turn_movements[RB_MAX_TURN_MOVEMENTS - 1] = event;
    }
    if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED) {
        g->recently_moved[g->n_recently_moved++] = card_id;
    } else {
        memmove(g->recently_moved, g->recently_moved + 1,
                (RB_MAX_RECENTLY_MOVED - 1) * sizeof(g->recently_moved[0]));
        g->recently_moved[RB_MAX_RECENTLY_MOVED - 1] = card_id;
    }
    /* Rust Selection.moved_cards (the resolver-owned per-resolution list). It
       is capped rather than a ring: a resolution's own moves are what a
       moved-count condition reads, and dropping the OLDEST would lose exactly
       the first moves of a long batch (q242 restores 20). */
    rb_resolver_moved_push(g, card_id);
    /* modifiers.rs:1934-1972 — the stage->stage (area) move arm, which the C
       fold used to drop on the floor, so the turn-level position flag and the
       opponent-cause watcher were only ever set by whichever call site
       remembered to do so by hand. Rust order: recently_moved is appended
       first, then the area-move arm runs, which is why the hook sits here and
       not at the top of the function.

       Rust guards the hook on `caused_by_opponent` (the moved card's owner
       differs from event.cause_player_id); that same test lives INSIDE the
       hook (game_state_abilities.c:1592-1593, abilities.rs:1054-1063, owner ==
       causer_player returns silently), so calling it unconditionally is
       behaviourally identical. */
    if (from_zone == RB_ZONEID_STAGE && to_zone == RB_ZONEID_STAGE) {
        g->position_change_occurred_this_turn = 1;
        /* modifiers.rs:1956 — `self.turn_area_movements.push(event.clone())`,
           the turn-level AREA-ONLY ordered log, immediately before the
           position flag at :1957 and the watcher hook at :1966-1971. The field
           now exists (rabuka.h:1436) and this is its ONLY writer; before this
           line it was declared and never written, which is also why the
           clear in rb_clear_card_movement_tracking was vacuous.

           The event is the same one already appended to batch_movements at the
           top of this function — Rust clones the same `event` into
           batch_movements, turn_movements and turn_area_movements — so the two
           C entries are built from identical fields.

           BOUNDED, unlike Rust's growable SmallVec: the C slot is
           RB_MAX_RECENTLY_MOVED (8). On overflow the OLDEST is dropped, the
           same sliding window g->recently_moved uses six lines above, because
           the only reader shape Rust supports here is
           `turn_area_movements.iter().rev().find(..)`
           (hooked_by_foreign_cause, abilities.rs:506-545) — a scan BACKWARD
           from the newest — so the newest 8 are the ones that answer.

           The reader itself is not this file's: game_state_abilities.c:2258
           still scans g->batch_movements for the same predicate. Swapping it
           to g->turn_area_movements is the exact Rust lookup and is noted in
           that file's comment. Behaviour is identical either way (batch_movements
           is a superset, filtered to stage->stage by the reader), so writing
           this field changes nothing observable today. */
        if (g->n_turn_area_movements < RB_MAX_RECENTLY_MOVED) {
            g->turn_area_movements[g->n_turn_area_movements++] = event;
        } else {
            memmove(g->turn_area_movements, g->turn_area_movements + 1,
                    (RB_MAX_RECENTLY_MOVED - 1) * sizeof(g->turn_area_movements[0]));
            g->turn_area_movements[RB_MAX_RECENTLY_MOVED - 1] = event;
        }
        rb_fire_opponent_cause_watchers_for_move(g, card_id, causer);
    }
}

/* -- record_cost_paid -- STILL NOT WRITTEN HERE, but the BLOCKER IS GONE.
   The port is game_state/mod.rs:404-414 (GameState::record_cost_paid), the ONLY
   writer of cards_paid_cost_this_turn:

       if let Some(cid) = self.ability_queue.current_entry().and_then(|e| e.card_id) {
           if !self.cards_paid_cost_this_turn.contains(&cid) {
               self.cards_paid_cost_this_turn.push(cid);
           }
       }

   A SET, not a tally: the clause it feeds is 「このメンバーが、自分のカードの
   能力のコストを支払うため」 (PL!-pb2-021-N 南ことり), which means "paid at
   least once this turn", so two payments by the same member must still read
   as one card. Mod.rs:397-398 states that explicitly. The 5 Rust call sites
   are cost/handlers.rs:1389,:1477 and ability/choice.rs:734,:763,:948.

   ⛔ THE OLD "BLOCKED" NOTE HERE WAS STALE AND IS NOW DEAD. It claimed the two
   members sat inside RbLiveSnapshot and that `g->cards_paid_cost_this_turn`
   "does not compile". Both were true when written and both are false now: a
   peer has since RELOCATED them onto GameState itself (rabuka.h:1418-1419,
   with the move documented at :1406-1417), so the field compiles and the
   clear in rb_clear_card_movement_tracking below is now LANDED.

   What is still missing is the WRITER and the READER, and both are outside
   this file:
     · writer — all 5 Rust call sites are in ability/cost/handlers.rs and
       ability/choice.rs, neither of which is this file's;
     · reader — ability/condition/card/comparison.rs:60-70 has no C branch at
       all, so condition.c never tests the paid_cost_this_turn flag and the
       clause falls through to the numeric path (comparison.rs:50-55 names the
       symptom: there was nothing to compare against, so it read as 'cost >= 0'
       and was permanently satisfied). condition.c is not this file's either.

   The body, verbatim, for whoever owns those call sites (the two-step
   current_entry read is rb_gsc_current_ability_source_card_id's,
   game_state_core.c:491-496):

       void rb_record_cost_paid(GameState *g) {
           if (!g) return;
           int cur = rb_queue_current_entry(g);
           if (cur < 0 || cur >= g->queue.n_entries) return;
           int cid = g->queue.entries[cur].card_id;
           if (cid < 0) return;
           for (int i = 0; i < g->n_cards_paid_cost_this_turn; i++)
               if (g->cards_paid_cost_this_turn[i] == cid) return;
           if (g->n_cards_paid_cost_this_turn < (int)(sizeof(g->cards_paid_cost_this_turn)
                                                     / sizeof(g->cards_paid_cost_this_turn[0])))
               g->cards_paid_cost_this_turn[g->n_cards_paid_cost_this_turn++] = cid;
       }

   It is left as a note rather than compiled because a definition with no
   caller and no prototype in include/rabuka.h (also not this file's) is
   exactly the "exists by name is not parity" shape PROGRESS.md warns about;
   the one caller is the thing that has to be written first. */
/* Rule 9.6.2.3: a cost is determined and paid when a card or ability is
   played, which is what makes 「コストを支払う」 a per-turn event. */

/* -- clear_card_movement_tracking --
   Mirror game_state/modifiers.rs:1994-2019
   (GameState::clear_card_movement_tracking). The old cite here said
   1920-1942, which is push_movement_event, a different function.

   Rust clears EIGHT turn-scoped structures. Five were already here; THREE
   LANDED with this edit, because their fields now exist; ONE still has no
   field.

     :1995 cards_moved_this_turn   -> g->moved_this_turn[]        HELD
     :1996 turn_movements          -> g->batch_movements[]        HELD (the C
                                      folds push_movement_event into
                                      rb_record_card_movement, so the event
                                      log and the per-card flag share one
                                      entry point)
     :1997 cards_appeared_this_turn -> g->cards_appeared_this_turn[] HELD
     :2001 cards_activated_this_turn -> STILL NO C FIELD. Requested shape is
                                      in the handover report; nothing writes it
                                      either, so this is a whole missing
                                      feature, not a missing clear line.
     :2004 cards_paid_cost_this_turn -> LANDED. The field was RELOCATED onto
                                      GameState (rabuka.h:1418-1419) by a peer,
                                      so the premise of the old note here — that
                                      the two members were stranded inside
                                      RbLiveSnapshot and `g->cards_paid_cost_
                                      this_turn` did not compile — is dead.
                                      The WRITER is still missing (all 5 Rust
                                      call sites are in ability/cost/handlers.rs
                                      and ability/choice.rs); see the
                                      record_cost_paid note above.
     :2014 card_appearance_source  -> g->card_appearance_source[]   HELD
     :2015 turn_area_movements     -> LANDED, field at rabuka.h:1436-1437,
                                      and this edit also added its only
                                      WRITER (rb_record_card_movement's
                                      stage->stage arm, Rust modifiers.rs:1956).
     :2018 mods.opp_cause_fired_keys -> LANDED, field at rabuka.h:466-467
                                      (`opp_cause_fired_keys[16]` +
                                      `n_opp_cause_fired_keys`). The clear
                                      here and at phase.c:698 is live: the
                                      former `s_opp_cause_fired[]` side table
                                      in game_state_abilities.c was retired
                                      in favour of this field, so it is now
                                      both written and read by the
                                      opponent-cause dedupe helpers.

   NOT cleared, matching Rust: g->recently_moved / recently_appeared.
   Call site in Rust: engine/src/turn/phases.rs:309, inside the victory /
   turn-rollover arm of advance_phase, immediately after turn_number += 1. */
void rb_clear_card_movement_tracking(GameState *g) {
    if (!g) return;
    rb_moved_this_turn_clear(g);
    g->n_batch_movements = 0;
    g->n_turn_movements = 0; /* modifiers.rs:3472 turn_movements.clear() */
    g->n_cards_appeared_this_turn = 0;
    /* modifiers.rs:2014 — `self.card_appearance_source.clear();`

       card_appearance_source is the SECOND HALF of the 「このターン中に登場した場合」
       condition and it MUST turn over with cards_appeared_this_turn. The
       condition reads the pair together (ability/condition/card.rs compares
       has_card_appeared_this_turn against get_card_appearance_source), and
       rb_get_card_appearance_source returns the FIRST matching entry — so
       without this, a source recorded on turn N stays answerable on turn
       N+1, N+2, ... forever, and a genuinely different later debut could never
       match because the stale turn-N entry is the one found. This is Rust's
       own reasoning, verbatim, at the clear site. */
    g->n_card_appearance_source = 0;
    /* modifiers.rs:2024-2027 — the three landed clears. Rust's own comments
       say why each is turn-scoped rather than cosmetic:
         :2024 `self.cards_activated_this_turn.clear();`
              「このターン中に…」 is a per-turn history; left uncleared, an
              activation from a previous turn keeps satisfying PL!-pb2-010-P＋
              and PL!-pb2-040-L forever. (NO C FIELD — see the table above.)
         :2027 `self.cards_paid_cost_this_turn.clear();`
              Same turnover for PL!-pb2-021-N: 「コストを支払う」 is a per-turn
              event, and a cost paid on a previous turn must not keep firing
              her 自動.
         :2038 `self.turn_area_movements.clear();`
         :2041 `self.mods.opp_cause_fired_keys.clear();`
              Opponent-cause watcher dedupe is turn-scoped: a given move can
              arm a marked watcher once, and the set resets with the movement
              data. */
    g->n_cards_paid_cost_this_turn = 0;
    g->n_turn_area_movements = 0;
    g->mods.n_opp_cause_fired_keys = 0;
}

/* ── revealed-pool provenance (Rust RevealedCardMeta.reveal_type) ───────────
   revealed_kind[] packs RB_REVEAL_* two bits per slot, index-aligned with
   revealed_cards[]. Rust keeps a full struct per card; the only field the
   logic paths read for a revealed_cards entry is reveal_type, and the only
   distinction they make is Yell|ReYell vs Ability|Cost|Untracked. */
static unsigned char rb_rk_get(const GameState *g, int idx) {
    return (unsigned char)((g->revealed_kind[idx >> 2] >> ((idx & 3) * 2)) & 3u);
}
static void rb_rk_set(GameState *g, int idx, int kind) {
    int shift = (idx & 3) * 2;
    g->revealed_kind[idx >> 2] = (unsigned char)(
        (g->revealed_kind[idx >> 2] & ~(3u << shift)) |
        (((unsigned)kind & 3u) << shift));
}

/* Index-aligned with revealed_cards[] alongside revealed_kind[]: stores
   owner + 1 (0 = Rust None, 1 = seat 0, 2 = seat 1) on GameState, exactly as
   Rust's RevealMeta.owner lives with the revealed cards. The only temporary
   pool swap (live.c rb_process_delayed_gained_effects) saves and restores
   g->revealed_owner_plus1 via rb_revealed_owner_save/restore. */

void rb_revealed_push_owner(GameState *g, int card_id, int kind, int owner) {
    if (!g || g->n_revealed < 0 || g->n_revealed >= RB_MAX_REVEALED_CARDS) return;
    rb_rk_set(g, g->n_revealed, kind);
    g->revealed_owner_plus1[g->n_revealed] =
        (owner == 0 || owner == 1) ? (unsigned char)(owner + 1) : 0u;
    g->revealed_cards[g->n_revealed++] = card_id;
}

void rb_revealed_push(GameState *g, int card_id, int kind) {
    rb_revealed_push_owner(g, card_id, kind, -1);
}

int rb_revealed_owner_at(const GameState *g, int idx) {
    if (!g || idx < 0 || idx >= g->n_revealed) return -1;
    unsigned char v = g->revealed_owner_plus1[idx];
    return v ? (int)v - 1 : -1;
}

void rb_revealed_owner_save(GameState *g, signed char *dst, int n) {
    if (!g || !dst || n <= 0) return;
    for (int i = 0; i < n && i < RB_MAX_REVEALED_CARDS; i++)
        dst[i] = (signed char)g->revealed_owner_plus1[i];
}

void rb_revealed_owner_restore(GameState *g, const signed char *src, int n) {
    if (!g || !src || n <= 0) return;
    for (int i = 0; i < n && i < RB_MAX_REVEALED_CARDS; i++)
        g->revealed_owner_plus1[i] = (unsigned char)src[i];
}

int rb_revealed_kind_at(const GameState *g, int idx) {
    if (!g || idx < 0 || idx >= g->n_revealed) return RB_REVEAL_UNTRACKED;
    unsigned char k = rb_rk_get(g, idx);
    /* Rust move_from_revealed's fallback for entries without meta: synthetic
       fixtures set yell_occurred instead (transport.rs:320-324). */
    if (k == RB_REVEAL_UNTRACKED && g->yell_occurred) return RB_REVEAL_YELL;
    return (int)k;
}

int rb_revealed_is_yell_at(const GameState *g, int idx) {
    int k = rb_revealed_kind_at(g, idx);
    return k == RB_REVEAL_YELL;
}

int rb_revealed_remove_at(GameState *g, int idx) {
    if (!g || idx < 0 || idx >= g->n_revealed) return -1;
    int cid = g->revealed_cards[idx];
    for (int j = idx; j + 1 < g->n_revealed; j++) {
        g->revealed_cards[j] = g->revealed_cards[j + 1];
        rb_rk_set(g, j, rb_rk_get(g, j + 1));
        g->revealed_owner_plus1[j] = g->revealed_owner_plus1[j + 1];
    }
    g->revealed_owner_plus1[g->n_revealed - 1] = 0u;
    g->n_revealed--;
    rb_rk_set(g, g->n_revealed, RB_REVEAL_UNTRACKED);
    return cid;
}

void rb_revealed_remove(GameState *g, int card_id) {
    if (!g) return;
    for (int i = 0; i < g->n_revealed; i++) {
        if (g->revealed_cards[i] == card_id) { rb_revealed_remove_at(g, i); return; }
    }
}

void rb_revealed_remove_all(GameState *g, int card_id) {
    if (!g) return;
    int i = 0;
    while (i < g->n_revealed) {
        if (g->revealed_cards[i] == card_id) rb_revealed_remove_at(g, i);
        else i++;
    }
}

/* -- deck-refresh pending event + prune_yell_reveals_after_deck_refresh --
   Rust Player::refresh (core/player.rs:798-799) sets
   `deck_refresh_pending_event = true`; GameState::collect_pending_player_events
   (abilities/event_bus.rs:65-76) harvests it at the next flush_events and calls
   prune_yell_reveals_after_deck_refresh (event_bus.rs:83-124), which drops
   revealed_cards/meta entries where meta.owner == seat && reveal_type in
   {Yell, ReYell} && the card is NOT in waitroom && IS in main_deck — a yell
   card that drained to the waitroom and was then shuffled back into the deck
   must not remain selectable as "revealed" (it would be duplicated out of the
   deck by a later move-from-revealed ability). Stored on GameState as
   g->deck_refresh_pending[2], mirroring Rust's Player.deck_refresh_pending_event;
   reset by GameState memset. */
void rb_deck_refresh_mark_pending(GameState *g, int seat) {
    if (g && (seat == 0 || seat == 1)) g->deck_refresh_pending[seat] = 1u;
}

void rb_deck_refresh_pending_reset(GameState *g) {
    if (!g) return;
    g->deck_refresh_pending[0] = 0u;
    g->deck_refresh_pending[1] = 0u;
}

void rb_prune_yell_reveals_after_deck_refresh(GameState *g, int seat) {
    if (!g || (seat != 0 && seat != 1)) return;
    if (g->n_revealed <= 0) return;
    const RbPlayer *P = &g->p[seat];
    for (int i = g->n_revealed - 1; i >= 0; i--) {
        int cid = g->revealed_cards[i];
        /* Raw kind (no yell_occurred fallback): Rust requires meta to exist,
           so an UNTRACKED entry without meta is never pruned. */
        if (rb_rk_get(g, i) != RB_REVEAL_YELL) continue;
        if (rb_revealed_owner_at(g, i) != seat) continue;
        int in_waitroom = 0;
        for (int k = 0; k < P->discard.n; k++)
            if (P->discard.cards[k] == cid) { in_waitroom = 1; break; }
        if (in_waitroom) continue;
        int in_deck = 0;
        for (int k = 0; k < P->deck.n; k++)
            if (P->deck.cards[k] == cid) { in_deck = 1; break; }
        if (!in_deck) continue;
        rb_revealed_remove_at(g, i);
    }
}

/* Consume the pending-refresh flag for `seat` (1 = a refresh happened since
   the last flush). rb_collect_pending_player_events (game_state_abilities.c)
   pairs this with the prune and the DeckRefreshed event dispatch. */
int rb_deck_refresh_take_pending(GameState *g, int seat) {
    if (!g || (seat != 0 && seat != 1)) return 0;
    int was = g->deck_refresh_pending[seat] != 0u;
    g->deck_refresh_pending[seat] = 0u;
    return was;
}

/* -- remove_revealed_card --
   Mirrors modifiers.rs:3503-3511 — remove the FIRST matching entry only.
   The previous body stripped every occurrence, so a card id revealed twice
   (two copies of the same template in the yell) lost both entries instead of
   one. */
void rb_remove_revealed_card(GameState *g, int card_id) {
    if (!g) return;
    for (int i = 0; i < g->n_revealed; i++) {
        if (g->revealed_cards[i] != card_id) continue;
        rb_revealed_remove_at(g, i);
        return;
    }
}

/* Mirror core/game_state/abilities/mod.rs:763 purge_revealed_snapshot:
 * `revealed_cards` is a VISIBILITY record, not a second home for the card.
 * Once a physical transfer (move_cards / atomic_take_for_transfer) re-homes
 * a card, any snapshot entry for it is stale: a later revealed-source effect
 * would copy the card a second time (arena_failure_g7 / g24). Rust calls this
 * at every physical-transfer primitive; the C's generic move_cards placement
 * in move_missing.c is its twin. Removes ALL occurrences, matching Rust's
 * remove_revealed_card_all. */
void rb_purge_revealed_snapshot(GameState *g, int card_id) {
    if (!g) return;
    int i = 0;
    while (i < g->n_revealed) {
        if (g->revealed_cards[i] == card_id) {
            rb_revealed_remove_at(g, i);
        } else {
            i++;
        }
    }
    /* Rust abilities/mod.rs:763-767 also retains the card OUT of BOTH
       per-seat cheer_revealed_cards buffers. The C twin stopped at
       revealed_cards[], so a yell snapshot survived the physical transfer and
       a later revealed-source effect / revealed_count still saw a card that
       had already left its zone (Q125 PL!S-bp2-024-L: Rust logged
       `[REMOVE_REVEALED_ALL] card=8109 before=7` after the hand->discard
       move; C kept all 7). */
    for (int seat = 0; seat < 2; seat++) {
        int *buf = seat == 0 ? g->player1_cheer_revealed_cards
                             : g->player2_cheer_revealed_cards;
        int *np = seat == 0 ? &g->n_player1_cheer_revealed_cards
                            : &g->n_player2_cheer_revealed_cards;
        int cap = (int)(sizeof(g->player1_cheer_revealed_cards) /
                        sizeof(g->player1_cheer_revealed_cards[0]));
        int n = *np;
        if (n < 0) n = 0;
        if (n > cap) n = cap;
        int w = 0;
        for (int r = 0; r < n; r++) {
            if (buf[r] != card_id) buf[w++] = buf[r];
        }
        *np = w;
    }
}

/* -- remove_revealed_cost_card -- E5
   Mirror modifiers.rs:2121-2132 (GameState::remove_revealed_cost_card):

       if let Some(index) = self.revealed_cost_cards.iter().position(|id| *id == card_id) {
           self.revealed_cost_cards.remove(index);
           if index < self.revealed_cost_card_meta.len() {
               self.revealed_cost_card_meta.remove(index);
           }
       }

   FIRST match only, same as rb_remove_revealed_card above: a card id revealed
   twice as a cost (two copies of the same print paid in one action) must lose
   one provenance entry, not both.

   `revealed_cost_card_meta` is a PARALLEL Vec<String> that Rust also drops at
   the same index. RbGameState has no member for it (rabuka.h:1606-1609 records
   this for the producer); it is display-only in Rust, so dropping it is exact.

   UNBLOCKED. rabuka.h:1591-1605 recorded this function as blocked on the
   producer `push_revealed_cost_card`, which has since landed at
   src/ability/cost.c:1913-1914 (revealed_cost_cards[] now has a real writer),
   so the reader is reachable and is ported here. */
void rb_remove_revealed_cost_card(GameState *g, int card_id) {
    if (!g) return;
    for (int i = 0; i < g->n_revealed_cost_cards; i++) {
        if (g->revealed_cost_cards[i] != card_id) continue;
        for (int j = i; j + 1 < g->n_revealed_cost_cards; j++)
            g->revealed_cost_cards[j] = g->revealed_cost_cards[j + 1];
        g->n_revealed_cost_cards--;
        return;
    }
}

/* -- remove_from_source_hands -- E6
   Mirror modifiers.rs:2139-2158 (GameState::remove_from_source_hands):

       let mut seen = HashSet::<i16>::default();
       for &cid in card_ids {
           if !seen.insert(cid) { continue; }
           // Only remove from hand if the card was from a cost reveal
           // (tracked in revealed_cost_cards). Non-cost reveals (deck peek, etc.)
           // should NOT remove from hand.
           if !self.revealed_cost_cards.contains(&cid) { continue; }
           for player in [&mut self.player1, &mut self.player2] {
               if let Some(pos) = player.hand.cards.iter().position(|&c| c == cid) {
                   player.hand.remove_card(pos);
                   break;
               }
           }
       }

   Three behaviours are load-bearing and all are preserved:
     * the `seen` set -- a DUPLICATE id in `card_ids` is removed once, and Rust's
       `seen.insert` also means the second pass never re-scans the hands;
     * the `revealed_cost_cards.contains` gate -- a deck-peek reveal is NOT a
       cost reveal, so the card must stay in hand. Removing it unconditionally is
       the difference between "peeked at it" and "paid with it";
     * the `break` -- at most ONE hand slot is cleared across BOTH seats, which is
       what Rust's `break` after `remove_card` does.

   Player::hand is RbHand == RbBag (rabuka.h:787-793) and
   `Hand::remove_card(pos)` is rb_hand_remove_card(player, index) (zones.c:653),
   which already shifts the tail down and decrements the count. */
void rb_remove_from_source_hands(GameState *g, const int *card_ids, int n_ids) {
    if (!g || !card_ids || n_ids <= 0) return;
    for (int i = 0; i < n_ids; i++) {
        int cid = card_ids[i];
        /* seen.insert -- skip an id already handled in this call. */
        int dup = 0;
        for (int k = 0; k < i; k++) if (card_ids[k] == cid) { dup = 1; break; }
        if (dup) continue;
        /* Only cost reveals leave the hand. */
        int is_cost_reveal = 0;
        for (int k = 0; k < g->n_revealed_cost_cards; k++)
            if (g->revealed_cost_cards[k] == cid) { is_cost_reveal = 1; break; }
        if (!is_cost_reveal) continue;
        /* Rust's `break` leaves the PLAYER loop, so the inner `break` below is
         * not enough on its own -- without the flag both seats would be
         * swept for one id. */
        int removed = 0;
        for (int pl = 0; pl < 2 && !removed; pl++) {
            RbPlayer *P = &g->p[pl];
            for (int pos = 0; pos < P->hand.n; pos++) {
                if (P->hand.cards[pos] != cid) continue;
                rb_hand_remove_card(P, pos);
                removed = 1;
                break;
            }
        }
    }
}

/* -- record_stage_position_swap -- E9
   Mirror modifiers.rs:1799-1857 (GameState::record_stage_position_swap). This is
   the SINGLE choke point Rust's three position-change branches each wrote out in
   full (effects/position.rs:1022 / :1061 / :1102 — an explicit `source_position`,
   a named `target_member`, and the `this_member` case), and the doc comment at
   modifiers.rs:1780-1798 says the sequencing is load-bearing.

   ⛔ NOT A DISPLAY/REPLAY GAP. A peer measured E9 that way; that is wrong and
   the readers are in the GAMEPLAY condition evaluator, not a UI:

     engine/src/ability/condition/state.rs:871   passes
             &self.game_state.position_change_events
     engine/src/ability/condition/state.rs:879   ordering comment (batch-scoped)
     engine/src/ability/condition/state.rs:929   source list for a state condition
     engine/src/ability/condition/state.rs:938   .position_change_events
     engine/src/ability/condition/state.rs:1162  .position_change_events

   game/display.rs:1858/1861 is the only DISPLAY reader, and it is a fifth.
   So every 「このターン、このメンバーがエリアを移動した」 / position-change state
   condition in the corpus reads an EMPTY vector in the C.

   In the C, g->position_change_events[] (rabuka.h:1534) had ZERO writers — its
   only mention was the reset at core/game_state_abilities.c:589 — so this
   function is the missing writer.

   The three steps, in Rust's order:
     1. the two PositionChangeEvents, BEFORE push_movement_event, because that
        call consumes the recently-moved snapshot and arms the opponent-caused
        watcher trigger (modifiers.rs:1788-1790);
     2. the source is recorded unconditionally, the target only when it is a real
        card (modifiers.rs:1791-1793) — the source slot is checked non-empty by
        the caller while the target slot may legitimately be empty;
     3. push_movement_event for the source, and again for the target when real. */
static void mods_push_movement_event(GameState *g, int moved_card_id,
                                      int src_zone, int dst_zone, int effect_only) {
    if (!g || moved_card_id < 0 || moved_card_id >= RB_MAX_CARD_IDS) return;
    /* Rust's mover_pid is `ability_queue.current_entry().map(|e| e.player_id)`
       (modifiers.rs:1812-1816). rb_record_card_movement's `causer` IS that seat
       — the C's fold of push_movement_event. rb_queue_current_entry returns an
       ENTRY INDEX (ability_queue.c:189-192), not a seat, and -1 when the queue
       is empty (the area_select answer runs the swap with no entry), which
       stamped cause_player_id=-1 into turn_area_movements and made the
       "own effect" area condition read the cause as the other seat. Resolve
       the entry's player_id to a seat, else fall back to the moved card's
       owner (the same fact Rust's owner_of_card path uses). */
    int seat = -1;
    int cur = rb_queue_current_entry(g);
    if (cur >= 0 && cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[cur].player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            seat = pid[1] - '1';
    }
    /* No current entry: Rust reads `mover_pid` as the empty string
       (modifiers.rs:3009-3013) -- the MOVER, never the moved card's owner.
       `queue.actor` is the C's surviving copy of that seat while a
       continuation resolves with the entry already taken (the same field
       choice.c:5244 trusts for the opponent:front swap). The old
       owner_of_card fallback made an OPPONENT-caused reposition of a p1
       member read as p1-caused: the foreign-cause hook stayed silent and the
       owner-side TAS scan armed a watcher Rust's mover-side scan cannot see
       (parity_trigger_paths S2/S3). Owner stays as the last resort for
       callers with no ability context at all. */
    if (seat < 0 && g->queue.actor >= 0 && g->queue.actor <= 1)
        seat = g->queue.actor;
    if (seat < 0) seat = rb_owner_of_card(g, moved_card_id);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[POS_EVENT] card=%d src=%d dst=%d seat=%d effect=%d\n",
                moved_card_id, src_zone, dst_zone, seat, effect_only);
    rb_record_card_movement(g, moved_card_id, src_zone, dst_zone, seat, effect_only);
}

/* Rule 11.11.1-11.11.2: ポジションチェンジ moves a member to another area and,
   when the destination is occupied, the member there moves back to the origin
   area -- the swap recorded here. */
void rb_record_stage_position_swap(GameState *g, int source_id, int source_index,
                                   int target_id, int target_index) {
    if (!g) return;
    /* queue.rs:236-243 -- this_batch_triggered_ability_ids lives for ONE batch.
       A position swap STARTS a new movement batch, so the keys of whatever ran
       before it must not veto its watchers: measured on parity_energy_position_
       delta B2.1, where the deploy of the watcher had recorded its key and the
       swap scan then read dup=1 with the condition passing. Cleared HERE rather
       than at scan entry, because the TAS batch-dedupe test (parity_auto_
       abilities) needs the set to survive repeated scans WITHIN one batch. */
    g->n_batch_triggered_keys = 0;
    /* Rust does NOT set activating_card here — it READS it (modifiers.rs:1823 /
       :1834 / :1843 / :1851) and takes the mover seat from the queue's current
       entry (modifiers.rs:1812-1816). The caller publishes activating_card, the
       same way rb_recalc_constants publishes it around its own per-card apply
       (triggers.c:1380-1381). */

    /* 1. the two events (modifiers.rs:1817-1838). effect_only is TRUE on both:
       modifiers.rs:1825 / :1835 pass `effect_only: true` literally. */
    int n_events = g->n_position_change_events;
    int cap_events = (int)(sizeof(g->position_change_events) /
                           sizeof(g->position_change_events[0]));
    if (source_id >= 0) {
        if (n_events < cap_events) {
            RbPositionChangeEvent *ev = &g->position_change_events[n_events++];
            ev->card_id   = source_id;
            ev->position  = target_index;
            /* modifiers.rs:1821 old_position: source_index. The `from`
               direction of area_direction reads THIS field, not `position`
               (condition/state.rs:555-559), so leaving it unwritten made
               「自分のステージのセンターエリアにいるメンバーがエリアを移動した
               とき」 (cards 2483 / 2484) unanswerable. `position` is Rust's
               new_position, which is what the `to` direction reads. */
            ev->old_position = source_index;
        }
    }
    if (target_id >= 0) {
        if (n_events < cap_events) {
            RbPositionChangeEvent *ev = &g->position_change_events[n_events++];
            ev->card_id   = target_id;
            ev->position  = source_index;
            /* modifiers.rs:1832 old_position: target_index (the mirror). */
            ev->old_position = target_index;
        }
    }
    g->n_position_change_events = n_events;

    /* 2. + 3. the movement events (modifiers.rs:1839-1856). Both are
       stage -> stage with effect_only = true (modifiers.rs:1845 / :1853). */
    mods_push_movement_event(g, source_id, RB_ZONEID_STAGE, RB_ZONEID_STAGE, 1);
    if (target_id >= 0)
        mods_push_movement_event(g, target_id, RB_ZONEID_STAGE, RB_ZONEID_STAGE, 1);
}

/* -- count_as_multiple_weight -- E10
   Mirror modifiers.rs:227-301 (GameState::count_as_multiple_weight). Returns how
   many cards `counted` is worth: 1 normally, `count_as` (>= 1) when the card
   carries a 常時 `count_as_multiple` whose own condition holds and whose
   `counted_by` list accepts the counting card.

   REACHABLE, MEASURED: exactly ONE `count_as_multiple` effect node in the 985
   abilities (count_as=2, counted_by="lily white", self_target=true,
   duration=as_long_as, plus one condition), on a member card — PL!-pb2-041-L
   春情ロマンティック. Census tool tools/census_e.c, over 2116 card-ability pairs /
   4925 effect nodes. Without this function that card is counted as 1 by
   card.rs:2124 / modifiers.rs:341.

   The `counting_card` resolution order (modifiers.rs:232-241) is: the explicit
   argument, else the queue's current entry card, else g->activating_card, and a
   `-1` anywhere in that chain falls through to the next; no card at all means 1. */
static int mods_effect_count_as(const AbilityEffect *e) {
    if (!e) return 0;
    { const char *rb_xv = rb_effect_extra(e, "count_as"); if (rb_effect_has_extra(e, "count_as")) return atoi(rb_xv); }
    return 0;
}

/* -- E10/E11/E12 shared helpers --------------------------------------------
   `card_database.get_card(id)` returns None for an id that is not a key, which
   is what both E10 (modifiers.rs:245-248) and E12 (modifiers.rs:361-363) test.
   In the C the card index IS the card id, so "is a key" is "does it decode". */
static int mods_card_exists(int card_id) {
    if (card_id < 0 || card_id >= RB_MAX_CARD_IDS) return 0;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)card_id, &c)) return 0;
    rb_free_card(&c);
    return 1;
}

/* GameState::owner_of_card (modifiers.rs:1663-1680), used by E10's condition
   evaluation (modifiers.rs:267-268) as the `self` player of the rule's own
   condition. Rust checks SIX zones per seat, in this order, and returns the
   first seat that holds it — so a card id present in both seats resolves to
   seat 0, which the C must reproduce rather than "fix". */
static int mods_owner_of_card(const GameState *g, int card_id) {
    if (!g) return -1;
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == card_id) return pl;
        for (int i = 0; i < P->hand.n; i++)    if (P->hand.cards[i] == card_id) return pl;
        for (int i = 0; i < P->live.n; i++)    if (P->live.cards[i] == card_id) return pl;
        for (int i = 0; i < P->energy.n; i++)  if (P->energy.cards[i] == card_id) return pl;
        for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == card_id) return pl;
        for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == card_id) return pl;
    }
    return -1;
}

unsigned rb_mods_count_as_multiple_weight(const GameState *g, int counted, int counting_card) {
    if (!g || counted < 0) return 1;
    /* modifiers.rs:232-244. */
    if (counting_card <= 0) {
        counting_card = -1;
        int cur = rb_queue_current_entry(g);
        if (cur >= 0 && cur < g->queue.n_entries) {
            int cid = g->queue.entries[cur].card_id;
            if (cid > 0) counting_card = cid;
        }
    }
    if (counting_card <= 0 && g->activating_card > 0) counting_card = g->activating_card;
    if (counting_card <= 0) return 1;               /* modifiers.rs:242-244 */
    if (!mods_card_exists(counted)) return 1;       /* modifiers.rs:245-248 */

    int n = rb_card_num_abilities((uint32_t)counted);
    for (int ai = 0; ai < n; ai++) {
        Ability ab;
        memset(&ab, 0, sizeof(ab));
        if (!rb_decode_card_ability((uint32_t)counted, ai, &ab)) continue;
        /* modifiers.rs:249-255 — the effect must live on a 常時 ability. */
        int constant = ab.triggers && strstr(ab.triggers, "\xe5\xb8\xb8\xe6\x99\x82") != NULL;
        const AbilityEffect *e = constant ? ab.effect : NULL;
        if (!e || rb_effect_action_type(e) != RB_ACTION_COUNT_AS_MULTIPLE) {
            rb_free_ability(&ab);
            continue;
        }
        /* modifiers.rs:265-276 — the rule's OWN condition, evaluated with the
           COUNTED card's owner as `self`. Evaluated through the engine's own
           entry point, which is the twin of card.rs's ConditionContext. */
        int cond_met = !e->has_condition || !e->condition ||
                       rb_eval_condition_for_host(g, mods_owner_of_card(g, counted),
                                                  counted, e->condition);
        if (!cond_met) { rb_free_ability(&ab); continue; }

        /* modifiers.rs:282-297 — `counted_by` is the list of groups whose effects
           SEE the weight; an empty list means any effect sees it. The extra
           arrives comma-joined, so it is split per token exactly as the corpus
           stores it. */
        const char *seen_by = NULL;
        { const char *rb_xv = rb_effect_extra(e, "counted_by"); if (rb_effect_has_extra(e, "counted_by")) seen_by = rb_xv; }
        if (seen_by && *seen_by) {
            const char *p = seen_by;
            int ok = 0;
            for (;;) {
                const char *comma = strchr(p, ',');
                size_t len = comma ? (size_t)(comma - p) : strlen(p);
                if (len > 0 && len < 128) {
                    char tok[128];
                    memcpy(tok, p, len); tok[len] = '\0';
                    if (rb_card_matches_group_str(counting_card, tok)) { ok = 1; break; }
                }
                if (!comma) break;
                p = comma + 1;
            }
            if (!ok) { rb_free_ability(&ab); continue; }
        }
        /* modifiers.rs:298 — `count_as_any().unwrap_or(2).max(1)`. */
        int weight = mods_effect_count_as(e);
        if (weight <= 0) weight = 2;
        rb_free_ability(&ab);
        return (unsigned)weight;
    }
    return 1;                                        /* modifiers.rs:300 */
}

/* -- weighted_zone_count -- E11
   Mirror modifiers.rs:308-343 (GameState::weighted_zone_count): count a zone's
   cards, honouring each card's count_as_multiple weight, filtered by
   card_type and group_names exactly as the UNWEIGHTED path does.

   REACHABLE, MEASURED: the single corpus `count_as_multiple` node above is the
   whole of it — the weight is only ever consulted from this one card, so
   landing E11 without E10 would have been dead code in one direction and a
   silent wrong count in the other.

   ⚠ AN EMPTY card_type MEANS "any" (modifiers.rs:317-318). Passing Some("")
   through the matcher matches nothing and counts zero cards, which is the
   comment's exact warning; the C's rb_card_matches_type returns 1 for an
   unrecognised filter, so the empty string is filtered out HERE rather than
   handed over. */
unsigned rb_mods_weighted_zone_count(const GameState *g, const int *cards, int n_cards,
                                     const char *card_type, const char *group_names,
                                     int counting_card) {
    if (!g || !cards || n_cards <= 0) return 0;
    const char *ct = (card_type && *card_type) ? card_type : NULL;
    char grp[256];
    const char *groups = NULL;
    if (group_names && *group_names) {
        size_t len = strlen(group_names);
        if (len < sizeof(grp)) { memcpy(grp, group_names, len + 1); groups = grp; }
    }
    unsigned total = 0;
    for (int i = 0; i < n_cards; i++) {
        int cid = cards[i];
        if (cid == RB_EMPTY_SLOT) continue;          /* modifiers.rs:323-324 */
        if (ct && !rb_card_matches_type(cid, ct)) continue;
        if (groups && *groups) {
            /* modifiers.rs:330-339 — `.any()` over the WHOLE comma-joined list,
               and an empty list means no group restriction at all. */
            const char *p = groups;
            int ok = 0;
            for (;;) {
                const char *comma = strchr(p, ',');
                size_t len = comma ? (size_t)(comma - p) : strlen(p);
                if (len > 0 && len < 128) {
                    char tok[128];
                    memcpy(tok, p, len); tok[len] = '\0';
                    if (rb_card_matches_group_str(cid, tok)) { ok = 1; break; }
                }
                if (!comma) break;
                p = comma + 1;
            }
            if (!ok) continue;
        }
        total += rb_mods_count_as_multiple_weight(g, cid, counting_card);
    }
    return total;
}

/* -- replacement_appear_wait_applies -- E12
   Mirror modifiers.rs:360-451 (GameState::replacement_appear_wait_applies):
   does an on-stage 常時 `replacement_appear_wait` rule hold `incoming` in WAIT as
   it appears in area `area_idx`?

   REACHABLE, MEASURED: TWO such effect nodes in the 985 abilities, both with
   position=center, heart_total_limit=4, heart_total_operator="<=",
   card_type=member_card, original_value=true, replacement=appear_wait
   (PL!-pb2-002-PP 絢瀬絵里 and its twin). Rust calls it from
   turn/phases.rs:1281 at the moment of placement.

   Every filter below is a Rust `continue`, so the function returns on the FIRST
   rule that survives all of them — which is why the loop order (both seats, then
   the three stage slots) is the corpus order and not a set. */
static int mods_printed_base_heart_total(int card_id) {
    Card c;
    if (!rb_decode_card_by_index((uint32_t)card_id, &c)) return 0;
    int total = 0;
    /* modifiers.rs:367-371 — `card.base_heart.hearts.values().fold(0, saturating_add)`,
       i.e. the PRINTED base-heart slice only. rb_card_total_hearts is the WRONG
       total here (it falls back to need_heart). */
    for (int i = 0; i < c.num_base && i < c.n_hearts; i++) total += c.heart_count[i];
    rb_free_card(&c);
    return total;
}

int rb_mods_replacement_appear_wait_applies(const GameState *g, int incoming, int area_idx) {
    fprintf(stderr, "[E12] applies? incoming=%d area=%d\n", incoming, area_idx);
    if (!g || incoming < 0 || !mods_card_exists(incoming)) return 0;
    if (!rb_card_is_member(incoming)) return 0;      /* modifiers.rs:364-366 */
    int printed = mods_printed_base_heart_total(incoming);

    for (int pl = 0; pl < 2; pl++) {
        for (int slot = 0; slot < RB_STAGE_SIZE; slot++) {
            int stage_id = g->p[pl].stage[slot];
            if (stage_id == RB_EMPTY_SLOT) continue;
            /* modifiers.rs:386-388 — a member is never in front of itself. */
            if (stage_id == incoming) continue;
            if (!mods_card_exists(stage_id)) continue;
            int n = rb_card_num_abilities((uint32_t)stage_id);
            for (int ai = 0; ai < n; ai++) {
                Ability ab;
                memset(&ab, 0, sizeof(ab));
                if (!rb_decode_card_ability((uint32_t)stage_id, ai, &ab)) continue;
                int constant = ab.triggers && strstr(ab.triggers, "\xe5\xb8\xb8\xe6\x99\x82") != NULL;
                const AbilityEffect *e = constant ? ab.effect : NULL;
                if (!e || rb_effect_action_type(e) != RB_ACTION_REPLACEMENT_APPEAR_WAIT) {
                    if (ab.effect &&
                        rb_effect_action_type(ab.effect) == RB_ACTION_REPLACEMENT_APPEAR_WAIT)
                        fprintf(stderr, "[E12] replacer host=%d ab=%d skipped: triggers=[%s] constant=%d\n",
                                stage_id, ai, ab.triggers ? ab.triggers : "(null)", constant);
                    rb_free_ability(&ab);
                    continue;
                }
                fprintf(stderr, "[E12] replacer host=%d ab=%d incoming=%d area=%d printed=%d\n",
                        stage_id, ai, incoming, area_idx, printed);
                /* modifiers.rs:409-412 — a waited HOST's rule does not apply. */
                const char *orient = rb_mods_get_orientation((RbMods *)&g->mods, stage_id);
                if (orient && !strcmp(orient, "wait")) { rb_free_ability(&ab); continue; }
                /* modifiers.rs:413-426 — the rule governs the AREA the incoming
                   member is entering, so it is compared against `area_idx` and
                   NOT against the host's own slot. */
                const char *pos = NULL;
                { const char *rb_xv = rb_effect_extra(e, "position"); if (rb_effect_has_extra(e, "position")) pos = rb_xv; }
                if (pos) {
                    int want = rb_stage_position_index(pos);
                    if (want < 0) { rb_free_ability(&ab); continue; }
                    if (want != area_idx) { rb_free_ability(&ab); continue; }
                }
                /* modifiers.rs:427-431 — card_type must be Member when present. */
                const char *ect = NULL;
                { const char *rb_xv = rb_effect_extra(e, "card_type"); if (rb_effect_has_extra(e, "card_type")) ect = rb_xv; }
                if (ect && strcmp(ect, "member_card")) { rb_free_ability(&ab); continue; }

                const char *limit_s = NULL, *op_s = NULL, *blade_s = NULL;
                if (rb_effect_has_extra(e, "heart_total_limit"))    limit_s = rb_effect_extra(e, "heart_total_limit");
                if (rb_effect_has_extra(e, "heart_total_operator")) op_s    = rb_effect_extra(e, "heart_total_operator");
                if (rb_effect_has_extra(e, "blade_limit"))          blade_s = rb_effect_extra(e, "blade_limit");
                if (limit_s && *limit_s) {
                    /* modifiers.rs:432-441 — default operator "<=", NOT the
                       compare_counts default (util.rs:1907 `.or(Some("<="))`). */
                    if (!op_s) op_s = "<=";
                    if (!rb_compare_counts(op_s, printed, atoi(limit_s))) {
                        rb_free_ability(&ab);
                        continue;
                    }
                } else if (blade_s) {
                    /* modifiers.rs:442-445 — a blade-bounded variant is not
                       modelled in Rust, and guessing one would be worse than
                       declining, so this is the same decline. */
                    rb_free_ability(&ab);
                    continue;
                }
                rb_free_ability(&ab);
                return 1;                            /* modifiers.rs:446 */
            }
        }
    }
    return 0;                                        /* modifiers.rs:450 */
}

/* -- clear_revealed_cards --
   Mirror modifiers.rs:1620-1623 (GameState::clear_revealed_cards).
   Rust clears revealed_cards AND revealed_card_meta; RbMods/GameState has no
   revealed_card_meta field (see field-addition request in the report).
   Call site in Rust: engine/src/turn/phases.rs:278, the first statement of the
   victory-determination arm of advance_phase — the same arm that calls
   rb_clear_card_movement_tracking at :310. */
void rb_clear_revealed_cards(GameState *g) {
    if (!g) return;
    g->n_revealed = 0;
    memset(g->revealed_kind, 0, sizeof g->revealed_kind);
    memset(g->revealed_owner_plus1, 0, sizeof g->revealed_owner_plus1);
}

/* Mirror modifiers.rs:3598 materialize_limbo_revealed: non-in-place revealed
   cards that are no longer in any physical zone (still held in limbo, e.g. a
   replaced yell batch) are placed into their owner's waitroom BEFORE the
   reveal pool is cleared. Ownerless (None) entries fail closed and are not
   materialized. */
void rb_materialize_limbo_revealed(GameState *g) {
    if (!g) return;
    for (int idx = 0; idx < g->n_revealed; idx++) {
        int k = rb_revealed_kind_at(g, idx);
        if (k == RB_REVEAL_ABILITY || k == RB_REVEAL_COST) continue;
        int cid = g->revealed_cards[idx];
        if (rb_card_in_any_physical_zone(g, cid)) continue;
        int seat = rb_revealed_owner_at(g, idx);
        if (seat != 0 && seat != 1) continue;
        RbPlayer *P = &g->p[seat];
        if (P->discard.n < RB_MAX_ZONE)
            P->discard.cards[P->discard.n++] = cid;
    }
}

/* ══════════════════════ constant cost modifiers ══════════════════════
   Port of game_state/modifiers.rs::recalculate_constant_cost_modifiers
   (engine/src/core/game_state/modifiers.rs:1433-1437, the public wrapper that
   collects the stage + hand constant ids) and of its one real body,
   recalculate_constant_cost_modifiers_with_ids (:1439-1654).

   Every 常時 ModifyCost effect on a stage or hand card is re-evaluated into
   two expected maps and then DIFFED against what was committed last time:
     · additive  (operation "add" / "subtract")  -> mods.cost[cid].add
     · absolute  (operation "set")               -> mods.cost[cid].set
   The previous body ("Simplified: reset and re-apply") re-applied
   mods.constant_cost[cid] through rb_mods_set_cost, which (a) turned every
   additive delta into an absolute set-override and (b) never dropped a bonus
   whose condition had stopped passing — stale costs accumulated forever.

   ONE CALL SITE, and that is the whole design. Rust calls this from exactly
   one place — the tail of recalculate_constants, at :1392, AFTER
   commit_constant_results (:1375) and BEFORE
   evaluate_success_zone_constant_modifiers (:1398) — and the C mirrors that
   placement exactly, at the tail of rb_recalc_constants
   (turn/triggers.c:1533). Two Rust facts make a second call site wrong
   rather than merely redundant:
     · commit_constant_results takes NO cost argument. Its parameters are
       exp_blade / exp_score / exp_heart / exp_prohibition /
       exp_global_need_heart / the three source lists / the two per-seat
       score bonuses (game_state/modifiers.rs:518-533, called at :1375-1386)
       — cost is not among them, so the main constant scan has no way to
       commit one.
     · recalculate_constants' `match effect.action` has no ModifyCost arm. It
       covers GainResource (:792), ModifyScore (:1028), Restriction (:1060),
       GainAbility (:1118), GainAbilityFromSource (:1202),
       ModifyRequiredHeartsGlobal (:1209) and Sequential (:1250) and nothing
       else — the only `ActionType::ModifyCost` test in this whole region is
       :1472, INSIDE recalculate_constant_cost_modifiers_with_ids itself — so
       no per-printed-effect cost arm exists to remove. Cost is owned
       end-to-end by the one diff-and-commit pass below. */

/* Rule 2.6 + 9.6.2.3.2: cost-increasing/decreasing effects are applied when
   the total cost to play is determined; 9.9.1.4→9.9.1.5 orders set-to-value
   before add/subtract. */
/* Typed extra getters (mirror AbilityEffect::{operation,value,location,…}_any) */
static int cost_extra_int(const AbilityEffect *e, const char *k, int fallback) {
    const char *v = rb_effect_extra(e, k);
    if (!v || !*v) return fallback;
    return atoi(v);
}
static int cost_extra_flag(const AbilityEffect *e, const char *k) {
    const char *v = rb_effect_extra(e, k);
    return v && !strcmp(v, "true");
}
static int csv_len(const char *csv) {
    if (!csv || !*csv) return 0;
    int n = 1;
    for (const char *p = csv; *p; p++) if (*p == ',') n++;
    return n;
}

/* LL-bp7-001's 「手札3枚捨てて10」 is a pre-play choice, not a passive constant
   (modifiers.rs:1159-1169): set 10 + location hand + 3 characters + optional. */
static int cost_is_ll_bp7_play_cost(const AbilityEffect *e) {
    const char *op = rb_effect_extra(e, "operation");
    if (!op || strcmp(op, "set") != 0) return 0;
    if (cost_extra_int(e, "value", 0) != 10) return 0;
    const char *loc = rb_effect_extra(e, "location");
    if (!loc || strcmp(loc, "hand") != 0) return 0;
    if (!cost_extra_flag(e, "optional")) return 0;
    return csv_len(rb_effect_extra(e, "characters")) == 3;
}

/* per_unit divisor (modifiers.rs:1194-1259). per_unit_location overrides the
   counting zone; "stage"+group filters by group, "under_member" flattens the
   2-D under-card structure, everything else defers to zone_cards.

   modifiers.rs:1216-1224 filters the stage through `effect.group_name()`, and
   core/card.rs:2462-2465 defines `group_name()` as `group_names.first()`. The
   extra therefore arrives comma-joined for a multi-entry list ("Aqours,SaintSnow",
   24 decoded effects), and the whole string was compared as ONE exact token, so
   the stage arm counted nothing. Split to the first entry — which is a no-op for
   the 813 single-entry filters. */
static const char *cost_group_name_first(const char *group_names, char *buf, size_t bufsz) {
    if (!group_names || !*group_names) return NULL;
    const char *comma = strchr(group_names, ',');
    size_t len = comma ? (size_t)(comma - group_names) : strlen(group_names);
    if (!buf || bufsz == 0) return group_names;
    if (len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_names, len);
    buf[len] = '\0';
    return buf;
}

static int cost_per_unit_count(const GameState *g, int pl, const AbilityEffect *e) {
    /* modifiers.rs:2694-2705 -- `per_unit_aggregate: "distinct_cost"` routes to
       hearts.rs:61-87 distinct_cost_units: DISTINCT EFFECTIVE COSTS among the
       under-member stack, not a card tally. The cost pass's zone table has no
       host id, so the stack is flattened across the seat exactly as the
       existing under_member arm below does. */
    const char *agg = rb_effect_extra(e, "per_unit_aggregate");
    if (agg && !strcmp(agg, "distinct_cost")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, under, RB_STAGE_SIZE * 16);
        RB_TIGHT_HEAP_ARRAY(int, host, RB_STAGE_SIZE * 16);
        RB_TIGHT_HEAP_ARRAY(int, seen, RB_STAGE_SIZE * 16);
        if (!under || !host || !seen) return 0;
#else
        int under[RB_STAGE_SIZE * 16];
        int host[RB_STAGE_SIZE * 16];
        int seen[RB_STAGE_SIZE * 16];
#endif
        int m = rb_stage_under_cards_with_hosts(&g->p[pl], under, host,
                                                 RB_STAGE_SIZE * 16);
        int n_seen = 0;
        for (int i = 0; i < m; i++) {
            if (!rb_card_is_member(under[i])) continue;
            Card c;
            if (!rb_decode_card_by_index((uint32_t)under[i], &c)) continue;
            int eff = c.cost + rb_mods_get_cost((RbMods *)&g->mods, under[i]);
            rb_free_card(&c);
            if (eff < 0) eff = 0;
            int dup = 0;
            for (int j = 0; j < n_seen; j++) if (seen[j] == eff) { dup = 1; break; }
            if (!dup && n_seen < RB_STAGE_SIZE * 16) seen[n_seen++] = eff;
        }
        return n_seen;
    }
    const char *per_unit_loc = rb_effect_extra(e, "per_unit_location");
    const char *loc = rb_effect_extra(e, "location");
    const char *count_zone = (per_unit_loc && *per_unit_loc) ? per_unit_loc
                             : ((loc && *loc) ? loc : "hand");
    const char *group_csv = rb_effect_extra(e, "group_names");
    char group_buf[128];
    const char *group = cost_group_name_first(group_csv, group_buf, sizeof group_buf);
    if (group && *group && !strcmp(count_zone, "stage")) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = g->p[pl].stage[s];
            if (id == RB_EMPTY_SLOT) continue;
            if (rb_card_matches_group_str(id, group)) n++;
        }
        return n;
    }
    if (!strcmp(count_zone, "under_member")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, under, RB_STAGE_SIZE * 16);
        RB_TIGHT_HEAP_ARRAY(int, host, RB_STAGE_SIZE * 16);
        if (!under || !host) return 0;
#else
        int under[RB_STAGE_SIZE * 16];
        int host[RB_STAGE_SIZE * 16];
#endif
        int m = rb_stage_under_cards_with_hosts(&g->p[pl], under, host,
                                                 RB_STAGE_SIZE * 16);
        if (!group || !*group) return m;
        int n = 0;
        for (int i = 0; i < m; i++)
            if (rb_card_matches_group_str(under[i], group)) n++;
        return n;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return 0;
#else
    int ids[RB_MAX_ZONE];
#endif
    return rb_zone_cards(g, pl, count_zone, ids, RB_MAX_ZONE);
}

/* Is this card a constant-cost host at all? A card that is in neither player's
   stage, hand nor energy zone cannot be the target of any 常時 ModifyCost, so a
   `set` override still sitting on it is provably stale. Membership set mirrors
   the p1_memberships / p2_memberships of modifiers.rs:1120-1137, which also
   chain in energy_zone. */
static int cost_is_constant_host(const GameState *g, int cid) {
    for (int pl = 0; pl < 2; pl++) {
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] == cid) return 1;
        for (int h = 0; h < g->p[pl].hand.n; h++)
            if (g->p[pl].hand.cards[h] == cid) return 1;
        for (int h = 0; h < g->p[pl].energy.n; h++)
            if (g->p[pl].energy.cards[h] == cid) return 1;
    }
    return 0;
}

/* Apply ONE constant-cost leaf (a `modify_cost`) printed on `cid`, owned by
   seat `pl`. Extracted from the ability loop so a `modify_cost` nested in a
   Sequential wrapper runs exactly the same rules as a flat one: Rust collects
   the leaves first (modifiers.rs:2531-2555) and applies each at :2559-2780.
   `wrapper` is the NEAREST enclosing Sequential; a leaf that carries no
   per-unit clause of its own inherits that wrapper's (:2657-2664), never an
   outer one. */
static void cost_apply_leaf(GameState *g, int pl, int cid,
                            const AbilityEffect *e, const AbilityEffect *wrapper,
                            RbSparseI16 *expected_add, RbSparseI16 *expected_set)
{
    if (!e || rb_effect_action_type(e) != RB_ACTION_MODIFY_COST) return;
    if (cost_is_ll_bp7_play_cost(e)) return;
    /* modifiers.rs:2594 — play-time optional payments (「このカードをプレイする際…」
       / 「プレイに際し…」) belong to the pre-play payment hook, never to the
       passive constant cost map. Mirrors util/cost.rs:281 is_play_time_cost. */
    if (e->text && (strstr(e->text, "プレイする際") || strstr(e->text, "プレイに際し")))
        return;
    /* Owner-zone gate for self-referential text (modifiers.rs:2619-2632):
       「手札にあるこのメンバーカード…」 (source hand) only while `cid` is in hand,
       「ステージにいるこのメンバー…」 (source stage) only while on stage. */
    int is_self_target =
        (e->self_target_field[0] && !strcmp(e->self_target_field, "true")) ||
        cost_extra_flag(e, "self_target");
    if (is_self_target) {
        const char *esrc = rb_effect_source_str(e) ? rb_effect_source_str(e) : rb_effect_extra(e, "source");
        if (esrc && !strcmp(esrc, "hand")) {
            int in_hand = 0;
            for (int h = 0; h < g->p[pl].hand.n; h++)
                if (g->p[pl].hand.cards[h] == cid) { in_hand = 1; break; }
            if (!in_hand) return;
        } else if (esrc && !strcmp(esrc, "stage")) {
            int on_stage = 0;
            for (int s = 0; s < RB_STAGE_SIZE; s++)
                if (g->p[pl].stage[s] == cid) { on_stage = 1; break; }
            if (!on_stage) return;
        }
    }
    /* modifiers.rs:2652 — aura-shaped discounts carrying `ability_filter`
       (Chika's 「能力を持たないメンバーカード…コストは1減る」) are priced at
       payment by calculate_play_cost_reduction / rb_compute_play_cost and
       MUST NOT also land in the constant map keyed on the ability OWNER
       (that wrote −1 onto Chika herself, and kept re-applying it). */
    if (rb_effect_extra(e, "ability_filter")) return;
    /* Rust evaluates effect.condition only here — unlike recalculate_constants
       it does NOT gate on activation_position (modifiers.rs:1187-1190). */
    int cond_met = !e->has_condition || !e->condition ||
                   rb_eval_condition_for_host_skip_phase(g, pl, cid, e->condition);
    if (!cond_met) return;

    int value = cost_extra_int(e, "value", 0);
    const AbilityEffect *pu = NULL;
    if (e->per_unit > 0 || cost_extra_flag(e, "per_unit")) pu = e;
    else if (wrapper && (wrapper->per_unit > 0 || cost_extra_flag(wrapper, "per_unit"))) pu = wrapper;
    if (pu) {
        int count = cost_per_unit_count(g, pl, pu);
        if (cost_extra_flag(pu, "exclude_self") && count > 0) count--;
        /* modifiers.rs:1569 `effect.per_unit_count_any().unwrap_or(1)`.
         * `per_unit_count_any()` is `filter_u8_getter!` (card.rs:1800-1805) —
         * a TYPED FIELD read, and vm.c:1040 fills only that field (never the
         * extras), so this extra-only read was always 0 and every 「N枚につき」
         * constant cost ran as 「1枚につき」. */
        int per_unit_count = pu->per_unit_count > 0 ? pu->per_unit_count : 1;
        const char *puc = rb_effect_extra(pu, "per_unit_count");
        if (pu->per_unit_count <= 0 && puc && *puc) per_unit_count = atoi(puc);
        if (per_unit_count < 1) per_unit_count = 1;
        value = (count / per_unit_count) * value;
    }
    const char *op = rb_effect_extra(e, "operation");
    if (!op || !*op) op = "add";
    if (!strcmp(op, "add")) {
        int16_t cur = rb_si16_get(expected_add, cid, 0);
        rb_si16_set(expected_add, cid, saturate_modifier((int64_t)cur + value), 0);
    } else if (!strcmp(op, "subtract")) {
        int16_t cur = rb_si16_get(expected_add, cid, 0);
        rb_si16_set(expected_add, cid, saturate_modifier((int64_t)cur - value), 0);
    } else if (!strcmp(op, "set")) {
        rb_si16_set(expected_set, cid, saturate_modifier(value), 0);
    }
}

/* Walk a 常時 effect tree and hand every modify_cost leaf to cost_apply_leaf.
   Rust's collect_constant_sequential_leaves (modifiers.rs:210-227) records the
   nearest Sequential wrapper for each leaf; this carries the same wrapper down. */
static void cost_scan_effect(GameState *g, int pl, int cid,
                             const AbilityEffect *e, const AbilityEffect *wrapper,
                             RbSparseI16 *expected_add, RbSparseI16 *expected_set)
{
    if (!e || !rb_effect_action_str(e)) return;
    if (rb_effect_action_type(e) == RB_ACTION_MODIFY_COST) {
        cost_apply_leaf(g, pl, cid, e, wrapper, expected_add, expected_set);
        return;
    }
    if (rb_effect_action_type(e) == RB_ACTION_SEQUENTIAL) {
        for (int i = 0; i < e->n_child; i++)
            cost_scan_effect(g, pl, cid, e->child[i], e, expected_add, expected_set);
    }
}

/* Scan stage + hand 常時 modify_cost effects and collect the expected constant
   add/set maps. Returns 1 when any stage/hand card carries a 常時 modify_cost
   ability (the bitmask pre-check used to skip decoding on ordinary boards). */
static int cost_scan_board(GameState *g, RbSparseI16 *expected_add,
                           RbSparseI16 *expected_set)
{
    const uint8_t NEED = (uint8_t)(RB_ABFLAG_CONSTANT | RB_ABFLAG_MOD_COST);
    int has_any_host = 0;
    for (int pl = 0; pl < 2 && !has_any_host; pl++) {
        for (int slot = 0; slot < RB_STAGE_SIZE + RB_MAX_HAND && !has_any_host; slot++) {
            int cid;
            if (slot < RB_STAGE_SIZE) {
                cid = g->p[pl].stage[slot];
            } else {
                int h = slot - RB_STAGE_SIZE;
                if (h >= g->p[pl].hand.n) break;
                cid = g->p[pl].hand.cards[h];
            }
            if (cid < 0) continue;
            int n_abilities = rb_card_num_abilities((uint32_t)cid);
            for (int ai = 0; ai < n_abilities; ai++) {
                if ((rb_card_ability_flags((uint32_t)cid, ai) & NEED) == NEED) {
                    has_any_host = 1;
                    break;
                }
            }
        }
    }
    rb_si16_clear(expected_add);
    rb_si16_clear(expected_set);
    if (!has_any_host) return 0;

    for (int pl = 0; pl < 2; pl++) {
        for (int slot = 0; slot < RB_STAGE_SIZE + RB_MAX_HAND; slot++) {
            int cid;
            if (slot < RB_STAGE_SIZE) {
                cid = g->p[pl].stage[slot];
            } else {
                int h = slot - RB_STAGE_SIZE;
                if (h >= g->p[pl].hand.n) break;
                cid = g->p[pl].hand.cards[h];
            }
            if (cid < 0) continue;

            int n_abilities = rb_card_num_abilities((uint32_t)cid);
            for (int ai = 0; ai < n_abilities; ai++) {
                if ((rb_card_ability_flags((uint32_t)cid, ai) & NEED) != NEED) continue;
                Ability ab;
                memset(&ab, 0, sizeof(ab));
                if (!rb_decode_card_ability((uint32_t)cid, ai, &ab)) continue;
                if (rb_ability_matches_trigger(&ab, "常時"))
                    cost_scan_effect(g, pl, cid, ab.effect, NULL,
                                     expected_add, expected_set);
                rb_free_ability(&ab);
            }
        }
    }
    return 1;
}

/* Trace-replay import helper: when a canonical block is loaded, committed M
   totals are imported directly while `constant_cost` is zeroed by the reset.
   rb_recalc_constants() withdraws `constant_cost` before reapplying its scan,
   so seed that ledger with exactly the constant share the current board
   produces. Seeding from committed totals instead would mistake one-shot cost
   modifiers for constants and erase them on the first recalc. */
void rb_seed_constant_cost_ledger(GameState *g) {
    if (!g) return;
    RbSparseI16 expected_add, expected_set;
    cost_scan_board(g, &expected_add, &expected_set);
    rb_si16_clear(&g->mods.constant_cost);
    /* Only claim constant ownership where the imported committed total is
       EXACTLY the stage/hand constant scan. A mismatch means the imported
       state also carries a one-shot/temporary cost delta that Rust's
       constant_cost ledger does not own; seeding such a card would make the
       next rb_recalc_constants() withdraw the temporary part with it. */
    for (unsigned i = 0; i < RB_SI16_CAP; i++) {
        uint16_t k1 = expected_add.s[i].k1;
        if (!k1) continue;
        int cid = (int)(k1 - 1);
        if (rb_mods_get_cost(&g->mods, cid) != expected_add.s[i].val) continue;
        if (rb_mods_get_cost_set(&g->mods, cid) != 0) continue;
        rb_si16_set(&g->mods.constant_cost, cid, expected_add.s[i].val, 0);
    }
}

void rb_recalculate_constant_cost_modifiers(GameState *g) {
    if (!g) return;

    /* Sparse maps (2 x 132 B = 264 B on stack, 0 B .bss; replaced two 8 KB
       [RB_MAX_CARD_IDS] arrays and two 4,096-entry scans). */
    RbSparseI16 expected_add, expected_set;
    int has_any_host = cost_scan_board(g, &expected_add, &expected_set);
    if (!has_any_host && g->mods.constant_cost.n == 0 && g->mods.cost.n == 0)
        return;

    if (expected_add.n || g->mods.constant_cost.n) {
        int16_t cids[RB_SI16_CAP * 2];
        int nc = 0;
        for (unsigned i = 0; i < RB_SI16_CAP; i++) {
            if (g->mods.constant_cost.s[i].k1)
                cids[nc++] = (int16_t)(g->mods.constant_cost.s[i].k1 - 1);
        }
        for (unsigned i = 0; i < RB_SI16_CAP; i++) {
            if (!expected_add.s[i].k1) continue;
            int16_t cid = (int16_t)(expected_add.s[i].k1 - 1);
            int dup = 0;
            for (int k = 0; k < nc; k++) if (cids[k] == cid) { dup = 1; break; }
            if (!dup) cids[nc++] = cid;
        }
        for (int k = 0; k < nc; k++) {
            int cid = cids[k];
            int old_add = rb_si16_get(&g->mods.constant_cost, cid, 0);
            int new_add = rb_si16_get(&expected_add, cid, 0);
            if (old_add == new_add) continue;
            if (old_add) rb_mods_remove_cost(&g->mods, cid, old_add);
            if (new_add) rb_mods_add_cost(&g->mods, cid, new_add);
            rb_si16_set(&g->mods.constant_cost, cid, (int16_t)new_add, 0);
        }
    }

    if (expected_set.n || g->mods.cost.n) {
        int16_t cids[RB_SI16_CAP + RB_MODMAP_CAP];
        int nc = 0;
        for (unsigned i = 0; i < RB_SI16_CAP; i++) {
            if (expected_set.s[i].k1)
                cids[nc++] = (int16_t)(expected_set.s[i].k1 - 1);
        }
        for (unsigned i = 0; i < RB_MODMAP_CAP; i++) {
            if (!g->mods.cost.s[i].k1) continue;
            int16_t cid = (int16_t)(g->mods.cost.s[i].k1 - 1);
            int dup = 0;
            for (int k = 0; k < nc; k++) if (cids[k] == cid) { dup = 1; break; }
            if (!dup) cids[nc++] = cid;
        }
        for (int k = 0; k < nc; k++) {
            int cid = cids[k];
            int16_t sv = rb_si16_get(&expected_set, cid, 0);
            if (sv) {
                rb_mods_set_cost(&g->mods, cid, sv);
            } else if (rb_mods_get_cost_set(&g->mods, cid) != 0 && !cost_is_constant_host(g, cid)) {
                rb_mods_clear_cost_set(&g->mods, cid);
            }
        }
    }
}

/* ═══════════════════════════════════════════════════════════════════════════
   E1 + E2 — the success/live-zone constant scan.

   RUST ORACLE. engine/src/core/game_state/modifiers.rs, tree master @ master,
   repo HEAD cf315a9ac5dedd1ca02caeadbfb13f0f74919e5c, cited BY CONTENT:
     E1  evaluate_success_zone_constant_modifiers   modifiers.rs:2188-2305
     E2  apply_success_zone_effect                  modifiers.rs:2309-2582

   WHY THIS FUNCTION EXISTS SEPARATELY FROM rb_recalc_constants. Rust splits the
   constant scan in two, and the split is load-bearing:

     * `recalculate_constants` main loop — STAGE ONLY. Its entry list comes from
       collect_reusable_constant_stage_effect_ids (modifiers.rs:453-455), which
       chains player1.stage.stage + player2.stage.stage and nothing else.
     * E1 — the four LIVE/SUCCESS bags (modifiers.rs:2232-2237): player1.live,
       player1.success, player2.live, player2.success.

   E1 is withdraw-then-reapply, which is what `success_zone_blade_bonuses`,
   `success_zone_heart_bonuses` and `success_zone_score_bonuses` exist for
   (game_modifiers.rs:244/247/250; the C arrays are rabuka.h:267-269). Rust
   `core::mem::take`s each ledger and immediately withdraws what it finds
   (modifiers.rs:2200-2214). Without those three arrays E1 cannot be written at
   all, and without E1 a previous live's success-zone bonus leaks into the next.

   MEASURED REACHABILITY (tools/census_e1_exact.c, run against this tree's own
   decoder; 2116 card-ability pairs, 4925 effect nodes, 2639 cards). The
   criterion is Rust's own: iterate the four live/success BAGS, take every
   printed ability whose triggers contain CONSTANT, and follow only the
   Sequential -> compound.actions recursion (which is the C's child[]):

     RUST modify_required_hearts      1   (cardid 291 = PL!-bp6-022-L)
     RUST gain_resource            176       (93 blade / 83 heart;
                                               20 position-filtered,
                                               18 group-filtered, 28 per_unit)
     RUST modify_score              29       (27 carry target=="live_total" as a
                                               TYPED FIELD; 2 use the per-card
                                               arm via self_target)
     RUST sequential                14
     RUST_E1_TOTAL                 220

     ⚠️ THE BRIEF'S "214" IS A MEMBER-ONLY COUNT AND IS NOT THE RIGHT
     QUESTION. Restricting the same walk to rb_card_is_member(cid) yields 214
     (0 / 174 / 26 / 14), which is where that figure comes from -- but Rust's E1
     never tests card type. It walks the bags (modifiers.rs:2232-2242) and takes
     whatever card ids are there. Cardid 291's type byte is 1 (live_card), so a
     member filter throws away precisely the one card whose
     modify_required_hearts arm is reachable, and reports that arm as dead. The
     honest total is 220, and modify_required_hearts is 1, not 0.

     Three independent methods, and the one disagreement is explained:
       tools/census_e1_exact.c   220  Rust-faithful dispatch, no card-type filter
       tools/census_e1_all.c     220  same actions, unconditional child[] walk
       tools/census_e.c           214  member-only, 6-link walk -- correct only
                                         for the member subset it measures
       tools/census_e1.c          226  overcount; its extra 12 were traced
                                         node-by-node (tools/census_e1_probe.c)
                                         and every one sits under gained_effect,
                                         i.e. the modify_score a 常時
                                         gain_ability GRANTS elsewhere.
                                         apply_success_zone_effect dispatches on
                                         the ability's OWN action -- gain_ability
                                         for all 8 of those cards, which falls
                                         into `_ => {}` (modifiers.rs:2580).

   `non_stackable` (modifiers.rs:2221/2280-2287) IS PORTED. An earlier revision
   of this comment called it "VERIFIED-INERT and NOT ported" on the strength of
   3 flagged nodes corpus-wide (cardid 288 modify_cost, 291
   modify_required_hearts, 466 modify_score; tools/census_e.c CENSUS-NS) with
   NS_KEY_COLLISIONS == 0. That census asked the wrong question: it compared the
   three flagged nodes WITH EACH OTHER, and the key is `action:text`, so what
   matters is two flagged nodes sharing BOTH -- which is what a second COPY of
   one card produces, and a deck holds 2-3 of every card. It also measured a
   scan, not this loop. The dedupe now lives in E1's apply loop; see the block
   above it.

   THE THREE success_zone_*_sources DISPLAY LEDGERS ARE DELIBERATELY ABSENT.
   Rust clears success_zone_{blade,heart,score}_sources alongside the bonus
   ledgers (modifiers.rs:2216-2218) and pushes a BonusSource per application
   (:2441/:2471/:2541/:2559). RbMods has no such members (AUDIT_core_state.md
   :679-681 lists all three as ABSENT) and no C reader exists for them, so they
   are UI-only and unobservable here.
   ═══════════════════════════════════════════════════════════════════════════ */

/* Rule 9.9.1: 常時 abilities are continuous effects, so the blade/heart/score
   changes they apply follow the 9.9.1.4→9.9.1.5 order; 2.9/2.10/2.11 are the
   heart/score/need-heart values they modify. */
/* Walk a comma-joined extra into up to `max` borrowed tokens. Rust's
 * heart_colors_any() and group_names_any() are &[String]/Option<&[String]>
   (card.rs:2031/2037) built by filter_opt_vec_ref_getter!, and the wire form
   arrives comma-joined (modifiers.rs:1422-1427 documents the same for
   group_names), so the C has to split. Returns the token count. */
static int sz_split_csv(const char *csv, const char **out, int max) {
    if (!csv || !*csv) return 0;
    int n = 0;
    const char *p = csv;
    while (n < max) {
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        if (len > 0) { out[n] = p; n++; }
        if (!comma) break;
        p = comma + 1;
    }
    return n;
}

/* E2. Rust modifiers.rs:2309-2582. Private in Rust (no `pub`), called only by
 * E1 and by itself through the Sequential arm, so this is file-static too.
 * `e` is non-const because the ModifyRequiredHearts arm hands it to
 * rb_execute_modify_required_hearts, whose prototype (rabuka.h:2447) predates
 * this caller and takes a mutable AbilityEffect. */
static void sz_apply_effect(GameState *g, int cid, int player_idx,
                            AbilityEffect *e) {
    if (!g || !e || !rb_effect_action_str(e)) return;
    if (player_idx < 0 || player_idx > 1) return;   /* modifiers.rs:2319-2323 */

    if (rb_effect_action_type(e) == RB_ACTION_MODIFY_REQUIRED_HEARTS) {
        /* modifiers.rs:2326-2342. REACHABLE: 1 node (tools/census_e1_exact.c).
           That node is cardid 291 = PL!-bp6-022-L (Dreamin' Go! Go!!), whose
           printed 常時 is 「…自分の元々のスコアが５以上の『μ's』のライブカードの
           必要ハートをheart0を2減らす」, and which sits in the SUCCESS zone.

           An earlier revision of this port declared this arm a VERIFIED-NOOP
           on a member-only count of 0. That count was wrong: Rust's E1 iterates
           the four live/success BAGS and never asks whether a card is a member
           (modifiers.rs:2232-2242), and cardid 291's type byte is 1
           (live_card), so a member filter discarded the only card that reaches
           here. Do not reintroduce that filter.

           The C mapping of Rust's three lines:
             AbilityResolver::new(db, Some(cid))  -> the host is published as
               g->activating_card, which is exactly how this tree's resolver
               reads it (src/ability/effects/score.c:33-37,
               `g->queue.resume_host >= 0 ? ... : g->activating_card`, with the
               comment "the host card currently resolving ... score.rs reads
               gs.activating_card").
             push_constant_context(owner_id)     -> rb_queue_push_constant_context
             execute_modify_required_hearts      -> rb_execute_modify_required_hearts,
               the port of required_hearts.rs:28-223 that triggers.c's own
               apply_constant_effect documents at :1006-1008.
             pop_constant_context()              -> rb_queue_pop_constant_context */
        int prev = g->activating_card;
        g->activating_card = cid;
        const char *owner_id = (player_idx == 0) ? "player1" : "player2";
        rb_queue_push_constant_context(g, owner_id);
        rb_execute_modify_required_hearts(g, player_idx, e);
        rb_queue_pop_constant_context(g);
        g->activating_card = prev;
        return;
    }

    if (rb_effect_action_type(e) == RB_ACTION_GAIN_RESOURCE) {
        /* modifiers.rs:2343-2486 */
        const char *resource = rb_effect_extra(e, "resource");
        if (!resource) resource = "";
        /* amount = resource_icon_count_any().unwrap_or(count_or(1))
           (:2346-2350). AbilityEffect has no typed `resource_icon_count`
           member (rabuka.h:92-144), so this extra read is the correct one and
           matches triggers.c:1520-1521, which does exactly this for the
           under-member blade pass. */
        int amount = cost_extra_int(e, "resource_icon_count", -999);
        if (amount == -999) amount = (e->count >= 0) ? e->count : 1;

        /* player = target_name() { self|自分 => owner, opponent|相手 => other,
           _ => owner }  (:2352-2360). target_name() is the TYPED `target`
           field (rabuka.h:97); reading an extra named "target" here would be
           wrong and reads 0 corpus-wide. */
        const char *tgt = e->target;
        int tgt_pl = player_idx;
        if (tgt && (!strcmp(tgt, "opponent") || !strcmp(tgt, "\xe5\xaf\xbe\xe6\x89\x8b")))
            tgt_pl = 1 - player_idx;

        /* candidates (:2374-2407): the target player's STAGE, skipping empty
         * slots, filtered by position and then by group membership. */
        const char *pos_req = rb_effect_extra(e, "position");
        const char *groups[16];
        int n_groups = sz_split_csv(rb_effect_extra(e, "group_names"), groups, 16);

        int candidates[RB_STAGE_SIZE];
        int n_cand = 0;
        for (int pos = 0; pos < RB_STAGE_SIZE; pos++) {
            int id = g->p[tgt_pl].stage[pos];
            if (id == RB_EMPTY_SLOT) continue;              /* idx != -1 */
            if (pos_req) {
                /* :2380-2392 -- "center" is index 1, left/left_side 0,
                 * right/right_side 2, anything else matches everything. */
                if (!strcmp(pos_req, "center")) { if (pos != 1) continue; }
                else if (!strcmp(pos_req, "left") || !strcmp(pos_req, "left_side")) { if (pos != 0) continue; }
                else if (!strcmp(pos_req, "right") || !strcmp(pos_req, "right_side")) { if (pos != 2) continue; }
            }
            if (n_groups > 0) {
                int ok = 0;
                for (int gi = 0; gi < n_groups && !ok; gi++)
                    if (rb_card_matches_group_str(id, groups[gi])) ok = 1;
                if (!ok) continue;
            }
            candidates[n_cand++] = id;
        }

        if (!strcmp(resource, "blade")) {
            /* :2423-2452 */
            for (int i = 0; i < n_cand; i++) {
                int target_id = candidates[i];
                rb_mods_add_blade(&g->mods, target_id, (int16_t)amount);
                rb_si16_add(&g->mods.success_zone_blade_bonuses, target_id, amount, 0);
            }
        } else if (!strcmp(resource, "heart")) {
            /* :2453-2483 */
            const char *colors[32];
            int n_colors = sz_split_csv(rb_effect_extra(e, "heart_colors"), colors, 32);
            /* per_color divides by the DECLARED colour count, before the
             * default is appended (:2455 vs :2459-2460). */
            int per_color = amount / (n_colors > 1 ? n_colors : 1);
            if (n_colors == 0) {
                colors[0] = "heart01";
                n_colors = 1;
            }
            for (int i = 0; i < n_cand; i++) {
                int target_id = candidates[i];
                for (int ci = 0; ci < n_colors; ci++) {
                    /* RbMods heart slots are the 8-bucket space, so narrow:
                       b_all -> 0, all -> 7, orange -> 8 (rb_mods_add_heart drops it). */
                    int hc = rb_heart_index((int)rb_parse_heart_color(colors[ci]));
                    rb_mods_add_heart(&g->mods, target_id, hc, (int16_t)per_color);
                    /* The ledger is indexed by the 8 stored heart colours. A
                     * colour string outside them (draw / score / any) maps
                     * above 7 and rb_mods_add_heart drops it; the ledger write
                     * is skipped for the same reason so the two can never
                     * disagree. Corpus colours are heart01..heart06 only. */
                    if (hc >= 0 && hc < 8) {
                        rb_si16_add(&g->mods.success_zone_heart_bonuses, rb_modkey2(target_id, hc), per_color, 0);
                    }
                }
            }
        }
        /* :2484 `_ => {}` -- any other resource contributes nothing. */
        return;
    }

    if (rb_effect_action_type(e) == RB_ACTION_MODIFY_SCORE) {
        /* modifiers.rs:2487-2572 */
        const char *tgt = e->target;
        int tgt_pl = player_idx;
        if (tgt && (!strcmp(tgt, "opponent") || !strcmp(tgt, "\xe5\xaf\xbe\xe6\x89\x8b")))
            tgt_pl = 1 - player_idx;

        /* value_or_count(1) (:2498) -- `value.or(count).unwrap_or(1)`. Neither
         * `value` nor `count` is a typed member except `count` (rabuka.h:98,
         * -1 = none), so `value` is the extra and `count` the field. */
        int value = cost_extra_int(e, "value", -999);
        if (value == -999) value = (e->count >= 0) ? e->count : 1;
        const char *op = rb_effect_extra(e, "operation");
        if (!op) op = "add";

        /* ---- THE live_total ARM. modifiers.rs:2510-2525. --------------
           「ライブの合計スコアを+1する」 modifies the zone OWNER's live total,
           not any one card, and Rust routes it here with NO membership test.
           It keys off `player_idx`, the zone the scanning card was found in --
           deliberately NOT `player`, the target resolved 16 lines earlier -- so
           an opponent-targeted live_total still credits the scan-side player.

           ALL 26 reachable modify_score nodes in the corpus land in this arm
           (MS_TARGET_FIELD_LIVE_TOTAL 26, MS_NO_LIVE_TOTAL_TARGET 0), so this
           is the whole of E1's score behaviour in practice.

           The C previously had no equivalent: src/turn/triggers.c's
           apply_constant_effect guarded the same effect on card_on_stage()
           (triggers.c:843), and a card reached through the live/success scan is
           by definition not on stage, so the arm contributed 0. That guard is
           gone as of the claimed triggers.c edit; do not reintroduce it here. */
        if (tgt && !strcmp(tgt, "live_total")) {
            int delta = value;   /* :2511 both arms are `value` in Rust */
            if (player_idx == 0)
                g->mods.p1_constant_total_score_bonus =
                    saturate_modifier((int64_t)g->mods.p1_constant_total_score_bonus + delta);
            else
                g->mods.p2_constant_total_score_bonus =
                    saturate_modifier((int64_t)g->mods.p2_constant_total_score_bonus + delta);
            return;              /* :2524 */
        }

        /* :2529-2533 -- self_target means "the scanning card itself"
         * (Angelic Angel's +5 self buff); otherwise the target player's whole
         * live-card zone. self_target_field is the TYPED field
         * (rabuka.h:143). */
        int targets[RB_MAX_LIVE_CARDS];
        int n_targets = 0;
        if (e->self_target_field[0] && !strcmp(e->self_target_field, "true")) {
            targets[n_targets++] = cid;
        } else {
            for (int i = 0; i < g->p[tgt_pl].live.n; i++) {
                int id = g->p[tgt_pl].live.cards[i];
                if (id == RB_EMPTY_SLOT) continue;
                if (n_targets < RB_MAX_LIVE_CARDS) targets[n_targets++] = id;
            }
        }
        for (int i = 0; i < n_targets; i++) {
            int target_id = targets[i];
            if (!strcmp(op, "set")) {
                rb_mods_set_score(&g->mods, target_id, (int16_t)value);
                rb_si16_set(&g->mods.success_zone_score_bonuses, target_id, (int16_t)value, 0);
            } else {
                rb_mods_add_score(&g->mods, target_id, (int16_t)value);
                rb_si16_add(&g->mods.success_zone_score_bonuses, target_id, value, 0);
            }
        }
        return;
    }

    if (rb_effect_action_type(e) == RB_ACTION_SEQUENTIAL) {
        /* modifiers.rs:2573-2579 -- recurse into compound.actions, which is the
         * C's child[] (rabuka.h:110-114 documents child[] as the mirror of
         * AbilityEffect::compound; the named branch pointers are separate wire
         * keys and are NOT compound.actions). Note there is no condition gate
         * and no non_stackable gate on this recursion -- Rust calls
         * apply_success_zone_effect directly, skipping the checks at :2268 and
         * :2280 which live in E1's own loop. */
        for (int i = 0; i < e->n_child; i++)
            sz_apply_effect(g, cid, player_idx, e->child[i]);
        return;
    }
    /* :2580 `_ => {}` */
}

/* E1. Rust modifiers.rs:2188-2305.
 * MUST be called AFTER rb_recalc_constants has published
 * p1/p2_constant_total_score_bonus (triggers.c:1565-1566), because the live_total
 * arm ADDS to those fields and Rust's equivalent runs after
 * commit_constant_results (modifiers.rs:1375 -> :1398). */
void rb_evaluate_success_zone_constant_modifiers(GameState *g) {
    if (!g) return;

    /* ── Withdraw what the previous pass contributed ── modifiers.rs:2200-2214.
       Rust core::mem::take's each ledger and withdraws through the matching
       remove_*_modifier. In C, "present in the map" is "the entry is non-zero",
       so a zero entry needs no withdrawal -- add/remove of 0 are no-ops anyway. */
    for (unsigned si = 0; si < RB_SI16_CAP; si++) {
        uint16_t k1 = g->mods.success_zone_blade_bonuses.s[si].k1;
        if (!k1) continue;
        int16_t b = g->mods.success_zone_blade_bonuses.s[si].val;
        if (b) rb_mods_remove_blade(&g->mods, (int)k1 - 1, b);
    }
    rb_si16_clear(&g->mods.success_zone_blade_bonuses);
    for (unsigned si = 0; si < RB_SI16_CAP; si++) {
        uint16_t k1 = g->mods.success_zone_score_bonuses.s[si].k1;
        if (!k1) continue;
        int16_t v = g->mods.success_zone_score_bonuses.s[si].val;
        if (v) rb_mods_remove_score(&g->mods, (int)k1 - 1, v);
    }
    rb_si16_clear(&g->mods.success_zone_score_bonuses);
    for (unsigned si = 0; si < RB_SI16_CAP; si++) {
        uint16_t k1 = g->mods.success_zone_heart_bonuses.s[si].k1;
        if (!k1) continue;
        int16_t h = g->mods.success_zone_heart_bonuses.s[si].val;
        int key = (int)k1 - 1;
        if (h) rb_mods_remove_heart(&g->mods, key / 8, key % 8, h);
    }
    rb_si16_clear(&g->mods.success_zone_heart_bonuses);

    /* ── Collect the entries up front ── modifiers.rs:2231-2257.
       Rust clones each AbilityEffect into a Vec "to avoid borrow conflicts",
       because the apply loop mutates self. The C has no borrow checker, but it
       has the same hazard in a different shape: the apply may re-enter
       rb_recalc_constants, so holding decoded Ability pointers across the loop
       would dangle. Collecting (card_id, player_index, ability_index) triples
       and re-decoding per iteration is the idiom already used by the
       constant-cost pass above (rb_recalculate_constant_cost_modifiers decodes
       inside its own loop) and by the per-scan dedupe set at triggers.c:140.

       BOTH live zones are scanned, not just the success one (:2225-2230):
       「自分のライブカード置き場**か**成功ライブカード置き場にあり」
       (PL!-pb2-038-L) is one disjunction, and the live-card half holds the card
       currently performing. */
    enum { SZ_MAX_ENTRIES = 256 };
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ent_cid, SZ_MAX_ENTRIES);
    RB_TIGHT_HEAP_ARRAY(int, ent_pl, SZ_MAX_ENTRIES);
    RB_TIGHT_HEAP_ARRAY(int, ent_ai, SZ_MAX_ENTRIES);
    if (!ent_cid || !ent_pl || !ent_ai) return;
#else
    int ent_cid[SZ_MAX_ENTRIES];
    int ent_pl[SZ_MAX_ENTRIES];
    int ent_ai[SZ_MAX_ENTRIES];
#endif
    int n_ent = 0;

    for (int pl = 0; pl < 2; pl++) {
        for (int bag = 0; bag < 2; bag++) {
            const RbBag *z = bag == 0 ? &g->p[pl].live : &g->p[pl].success;
            for (int i = 0; i < z->n; i++) {
                int cid = z->cards[i];
                if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;  /* :2239-2242 */
                int n_ab = rb_card_num_abilities((uint32_t)cid);
                for (int ai = 0; ai < n_ab; ai++) {
                    Ability probe;
                    int ok = 0;
                    if (rb_decode_card_ability((uint32_t)cid, ai, &probe)) {
                        /* :2245-2254 -- the trigger must contain CONSTANT
                         * (triggers.rs:21 `pub const CONSTANT: &str = "常時";`)
                         * and the ability must carry an effect. */
                        ok = probe.triggers &&
                             strstr(probe.triggers, "\xe5\xb8\xb8\xe6\x99\x82") &&
                             probe.effect != NULL;
                        rb_free_ability(&probe);
                    }
                    if (ok && n_ent < SZ_MAX_ENTRIES) {
                        ent_cid[n_ent] = cid;
                        ent_pl[n_ent] = pl;
                        ent_ai[n_ent] = ai;
                        n_ent++;
                    }
                }
            }
        }
    }

    /* ── Apply ── modifiers.rs:2259-2291. */
    /* modifiers.rs:2221 -- `let mut local_non_stackable: HashSet<String>`. The
     * set is LOCAL to one evaluation, so Rust rebuilds it from empty on every
     * pass, and its key at :2281 is `format!("{}:{}", effect.action,
     * effect.text)` -- the action SPELLING and the effect TEXT, not a card id.
     * That is the whole rule 「この効果は重複しない」 states: two INSTANCES of
     * one non-stackable card sitting in the four live/success bags collapse to
     * one application, and so do two different cards whose flagged effects
     * happen to share an action and a text.
     *
     * The C HAD NO SUCH SET. `non_stackable` was decoded into the effect's
     * extras table (src/ability/vm.c:844-847) and rb_effect_non_stackable_any
     * (src/core/card.c:771) could read it, but nothing in this loop consulted it,
     * so every flagged node applied once per copy in the zone. The earlier
     * comment in this file claimed the dedupe was "VERIFIED-INERT" because the
     * three corpus-wide flagged nodes (cards 288 / 291 / 466) carry distinct
     * actions AND distinct texts -- which is true ACROSS CARDS and says nothing
     * about a second copy of the SAME card, which is exactly what a deck of 2-3
     * copies produces. The census was the wrong question. Measured against the
     * corpus instead: PL!-bp6-022-L ab#0 (cardid 291, modify_required_hearts,
     * non_stackable) is the reachable instance, and
     * tests/test_parity_required_hearts.c::j_non_stackable is the two-distinct-
     * copies case. Rust reaches this loop through BOTH `recalculate_constants`
     * (modifiers.rs:1398) and `evaluate_success_zone_constant_abilities`
     * (modifiers.rs:2187), so the fixture's `rb_recalc_constants` call is on the
     * real path and the two engines differ.
     *
     * Cap: one key slot per collected entry, so the loop cannot outrun the
     * array. Every flagged entry that reaches the cap is still applied, which is
     * the fail-open direction and matches Rust's `insert` never failing. */
    char **ns_keys = NULL;
    int n_ns = 0;
    if (n_ent > 0)
        ns_keys = (char **)calloc((size_t)n_ent, sizeof(char *));

    for (int i = 0; i < n_ent; i++) {
        int cid = ent_cid[i];
        int pl  = ent_pl[i];
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)cid, ent_ai[i], &ab)) continue;
        AbilityEffect *e = ab.effect;
        if (!e) { rb_free_ability(&ab); continue; }

        /* :2260-2261 -- activating_card is published for the whole entry and
         * restored on every exit path, because rb_recalc_constants re-enters. */
        int prev_activating = g->activating_card;
        g->activating_card = cid;

        /* :2267-2271 -- ConditionContext::new_with_self(self, self_player);
         * `self_player` is the seat whose bag the card was found in, which is
         * what `actor` means for rb_eval_condition_for_host. There is NO
         * activation_position gate here (unlike recalculate_constants :681) and
         * NO ability-invalidation check -- Rust has neither in E1. */
        int cond_met = 1;
        if (e->has_condition && e->condition)
            cond_met = rb_eval_condition_for_host_skip_phase(g, pl, cid, e->condition);
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SZ_ENTRY] cid=%d pl=%d ai=%d has_cond=%d cond=%p cond_met=%d action=%s\n",
                    cid, pl, ent_ai[i], e->has_condition, (void *)e->condition, cond_met,
                    rb_effect_action_str(e) ? rb_effect_action_str(e) : "-");

        /* :2276-2287 -- the non-stackable gate, AFTER the condition and BEFORE
         * the apply. :2276-2279's `if !cond_met { continue }` is folded into
         * `cond_met` above, so both Rust exits share one `continue`. */
        int apply = cond_met;
        if (apply) {
            int ns_flag = 0;
            if (rb_effect_non_stackable_any(e, &ns_flag) && ns_flag && ns_keys) {
                const char *a = rb_effect_action_str(e) ? rb_effect_action_str(e) : "";
                const char *t = e->text ? e->text : "";
                size_t klen = strlen(a) + strlen(t) + 2;
                char *key = (char *)malloc(klen);
                if (key) {
                    snprintf(key, klen, "%s:%s", a, t);
                    int dup = 0;
                    for (int k = 0; k < n_ns; k++)
                        if (!strcmp(ns_keys[k], key)) { dup = 1; break; }
                    if (dup) apply = 0;                       /* :2282-2285 */
                    else if (n_ns < n_ent) ns_keys[n_ns++] = key;  /* :2286 */
                    else free(key);
                }
            }
        }

        if (apply) sz_apply_effect(g, cid, pl, e);          /* :2289 */

        g->activating_card = prev_activating;
        rb_free_ability(&ab);
    }
    for (int k = 0; k < n_ns; k++) free(ns_keys[k]);
    free(ns_keys);
}

/* E3. Rust modifiers.rs:2147-2150.
 *
 *   pub fn evaluate_success_zone_constant_abilities(&mut self) {
 *       self.mods.need_heart_modifiers.clear();
 *       self.evaluate_success_zone_constant_modifiers();
 *   }
 *
 * The first statement is the part the C genuinely lacks: rb_recalc_constants'
 * prologue (triggers.c:1368-1376) withdraws only the constant_need_heart LEDGER,
 * so a need-heart grant from any NON-constant source survives, where Rust's
 * clear() drops the whole map. Clearing mods.need_heart[] here reproduces that.
 * It does NOT touch constant_need_heart[], which is the C's stand-in for Rust's
 * separate constant_need_heart_global_bonuses map -- Rust's clear() does not
 * touch that map either.
 *
 * Call sites (Rust turn/live.rs:1326 and turn/trigger_scan.rs:360) are in
 * src/turn/live.c and the trigger scan, neither of which this file owns. */
void rb_evaluate_success_zone_constant_abilities(GameState *g) {
    if (!g) return;
    rb_modmap_clear(&g->mods.need_heart);
    rb_evaluate_success_zone_constant_modifiers(g);
}

/* E4. Rust modifiers.rs:2159-2182.
 *
 *   for snap in &self.performance_snapshots {
 *       for &(cid, color, ref entry) in &snap.performance_need_heart_modifiers {
 *           if !restored.insert((cid, color)) { continue }
 *           let target = self.mods.need_heart_modifiers.entry(cid).or_default()
 *                        .entry(color).or_default();
 *           if entry.set != 0 && target.set == 0 { target.set = entry.set; }
 *           target.additive += entry.additive;
 *       }
 *   }
 *
 * The dedupe is load-bearing and its own comment says why: "the same global
 * modifier may appear in multiple players' snapshots, causing double-counting".
 * Restoring set only when the target has none (:2176-2178) is likewise exact --
 * a snapshot never overwrites a set that is already present.
 *
 * REACHABILITY CAVEAT, stated plainly: the PRODUCER does not exist in C yet.
 * RbLiveSnapshot.performance_need_heart_modifiers[] (rabuka.h:1375) and its
 * counter (:1376) have 0 writers -- Rust flattens mods.need_heart into the
 * snapshot at the head of execute_performance_phase (turn/phases.rs:320-333)
 * and build_snapshot stores it (turn/live.rs:3179), and the head of the
 * performance phase in src/turn/phase.c was never ported. With an empty list
 * this loop is correctly a no-op today. It is landed anyway because it is a
 * ~15-line exact body that becomes live the moment the producer lands, and
 * because the alternative -- leaving the reader absent -- is what kept this
 * cluster blocked for four waves.
 * ⛔ BLOCKED-ON: src/turn/phase.c -- flatten g->mods.need_heart[cid][color] for
 * every non-zero entry into the pending RbLiveSnapshot before it is pushed
 * (rb_gsc_push_performance_snapshot, game_state_abilities.c).
 *
 * UPDATE 2026-12-23: the capture now feeds a first-occurrence UNION on
 * GameState (RbPerfNeedHeartUnion) instead of a per-snapshot array, because
 * this loop's dedupe means only the first entry per (cid, colour) is ever
 * applied. The loop below therefore walks the union; behaviour is identical
 * and it no longer loses entries when the snapshot ring wraps. */
void rb_restore_performance_need_heart_modifiers(GameState *g) {
    if (!g) return;
    /* The union is already deduped by (card_id, colour) in first-occurrence
       order -- the same order Rust's `restored` HashSet produces when it walks
       performance_snapshots oldest-first. No per-call `seen` set is needed
       (the old static 4096-byte bitset is gone too). */
    for (int i = 0; i < g->perf_need_heart_union.n; i++) {
        const RbPerfNeedHeartMod *m = &g->perf_need_heart_union.e[i];
        int cid   = m->card_id;
        int color = m->color;
        if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;
        if (color < 0 || color >= 8) continue;
        const RbModifierEntry *entry = &m->entry;
        int key = rb_modkey2(cid, color);
        RbModifierEntry *target = rb_modmap_ref(&g->mods.need_heart, key);
        if (!target) continue;
        if (entry->set != 0 && target->set == 0) target->set = entry->set;
        target->add = saturate_modifier((int64_t)target->add + entry->add);
        if (target->set == 0 && target->add == 0) rb_modmap_clear_key(&g->mods.need_heart, key);
    }
}

/* -- on_cards_left_zones --
   Mirror modifiers.rs:1673-1685 (GameState::on_cards_left_zones): the single
   choke point for rule 4.1.4 zone-exit cleanup (a card that changes zones is a
   NEW card — all runtime state resets). Rust takes a slice and loops; the C
   port takes one card id per call and the zone-exit paths must call it per
   card (Rust call sites: move_cards.rs:339, :1370, :2278, :2548).

   Rust clears clear_all_for_card + clear_gained_abilities_for_card; the latter
   drops FOUR maps (modifiers.rs:1666-1671). The C port clears the two it can
   hold: the modifier tables and g->gained_card_abilities[]. constant_gained_
   abilities, gained_abilities and gained_ability_sources have no C field — see
   the field-addition request in the report. */
void rb_on_cards_left_zones(GameState *g, int card_id) {
    if (!g || card_id < 0 || card_id >= RB_MAX_CARD_IDS) return;
    rb_mods_clear_card(&g->mods, card_id);
    int gained_changed = 0;
    for (size_t i = 0; i < sizeof(g->gained_card_ids) / sizeof(g->gained_card_ids[0]); i++) {
        if (g->gained_card_ids[i] != card_id) continue;
        for (int j = 0; j < g->gained_card_n[i]; j++) {
            rb_free_ability(&g->gained_card_abilities[i][j]);
        }
        memset(g->gained_card_abilities[i], 0, sizeof(g->gained_card_abilities[i]));
        g->gained_card_n[i] = 0;
        g->gained_card_ids[i] = -1;
        gained_changed = 1;
    }
    if (gained_changed) rb_recalc_constants(g);
}
