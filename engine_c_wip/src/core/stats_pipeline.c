/* -- REACHABILITY OF THE THREE UNCALLED EXPORTS (measured 2026-10-02) ------

   rb_effective_blade_parts / rb_member_heart_detail / rb_need_satisfied have
   ZERO callers in src/. Correction to the audit brief: they are NOT
   zero-caller in tests/ -- all three are exercised by
   tests/test_parity_stats_pipeline.c (:226, :234 for the blade parts;
   :253, :259 for the heart detail; :318, :320, :325, :331, :337 for
   need_satisfied) and rb_member_heart_detail also by
   tests/test_parity_characterization_extra.c:1099. None may be deleted.

   WHY THEY HAVE NO src/ CALLER: their only production consumer is the Rust
   build_member_contributions (engine/src/turn/live.rs:1844), which reaches
   them at live.rs:1872 (member_heart_detail) and live.rs:1884
   (effective_blade_parts) and pushes the result into a Vec of
   MemberContribution. The C port's live phase has no such struct, so there
   is nowhere to put the result. That is a MISSING-TYPE request against
   include/rabuka.h (owner: whoever owns the header), not a porting defect:
   these three bodies are faithful to engine/src/core/stats_pipeline.rs
   :80-89, :142-182 and :258-279.

   The Rust twin of need_satisfied has ZERO callers in engine/src AND in
   engine/tests (it is only the definition at stats_pipeline.rs:258), so it
   is an unused convenience API there too; the C test coverage is its only
   exerciser, which is exactly why it must be kept.

   REQUIRED TYPE -- Rust engine/src/core/types.rs:515-531:

       typedef struct {
           int         source_id;        // i16
           uint8_t     slot;             // u8
           uint8_t     base_hearts[8];
           uint8_t     bonus_hearts[8];
           uint8_t     base_blades;
           uint8_t     bonus_blades;
           uint8_t     base_notes;
           uint8_t     bonus_notes;
           uint8_t     draw_icons;
           // ability_heart_bonuses : Vec<AbilityBonus>  (live.rs:3035 populates)
           // ability_blade_bonuses : Vec<AbilityBonus>
           const char *card_no;          // ArcStr, owned
           int         is_wait;          // bool
           uint8_t     transform_delta[8];
       } RbMemberContribution;

   draw_icons counts HeartColor::Draw entries of card.special_heart
   (live.rs:1863-1869); is_wait is
   mods.orientation[card_id] == CardOrientation::Wait (live.rs:1886-1889).
   The two AbilityBonus vectors need their own bounded C shape. Until the
   header lands, rb_effective_blade_parts and rb_member_heart_detail have
   nowhere to hand their results; rb_need_satisfied is blocked on the same
   struct, because the Rust live pass/fail is recorded per
   MemberContribution owner. */

#include "rabuka_internal.h"
#include <stdio.h>
#include <string.h>

static int sp_heart_index(uint8_t color) {
    /* HeartColor::index() -- ONE definition, shared with the ability effects
       (state.c). Orange comes back as 8 and must be DROPPED by the caller:
       cheer.rs guards `idx < 8`, so an orange heart never fills a bucket.
       Rule 2.1.1.1: orange (橙) is one of the heart icon colours; Rule
       2.1.1.4: it is never a colour a player may choose. */
    return rb_heart_color_index((int)color);
}

static int sp_any_hearts(const int hearts[8]) {
    for (int i = 0; i < 8; i++) {
        if (hearts[i] > 0) return 1;
    }
    return 0;
}

static void sp_debug_hearts(const char *tag, int card_id, const int hearts[8]) {
    if (!rb_ability_debug_enabled()) return;
    fprintf(stderr,
            "[%s] card=%d hearts=[%d,%d,%d,%d,%d,%d,%d,%d]\n",
            tag, card_id, hearts[0], hearts[1], hearts[2], hearts[3],
            hearts[4], hearts[5], hearts[6], hearts[7]);
}

/* Rule 2.9.2: hearts are shown by heart icons; Rule 2.9.3: a member's several
   heart-icon columns are all its hearts, so every base entry is summed into
   its colour bucket. */
static void sp_card_base_hearts(int card_id, int out[8]) {
    memset(out, 0, 8 * sizeof(int));
    if (card_id < 0 || card_id >= RB_MAX_CARD_IDS) return;

    Card card;
    if (!rb_decode_card_by_index((uint32_t)card_id, &card)) return;
    for (int i = 0; i < card.num_base && i < card.n_hearts; i++) {
        int idx = sp_heart_index(card.heart_color[i]);
        if (idx >= 0 && idx < 8) out[idx] += card.heart_count[i];
    }
    rb_free_card(&card);
}

/* Rule 2.11.2/2.11.2.1: need hearts are the heart-note section of a live
   card; each note is a colour with the required count beneath it. */
static int sp_card_need_hearts(int card_id, int out[8]) {
    memset(out, 0, 8 * sizeof(int));
    if (card_id < 0 || card_id >= RB_MAX_CARD_IDS) return 0;

    Card card;
    if (!rb_decode_card_by_index((uint32_t)card_id, &card)) return 0;
    int start = card.num_base + card.num_blade;
    for (int i = start; i < start + card.num_need && i < card.n_hearts; i++) {
        int idx = sp_heart_index(card.heart_color[i]);
        if (idx >= 0 && idx < 8) out[idx] += card.heart_count[i];
    }
    int has_need = card.num_need != 0;
    if (rb_ability_debug_enabled()) {
        fprintf(stderr, "[NEED_DECODE] card=%d base=%d blade=%d need=%d n_hearts=%d out=%d,%d,%d,%d,%d,%d,%d,%d\n",
                card_id, card.num_base, card.num_blade, card.num_need, card.n_hearts,
                out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7]);
    }
    rb_free_card(&card);
    return has_need;
}

/* The Q115/Q127 layering, isolated: per-colour SET first, then additive
   stacking on top (Q115: apply the set-to-value effect first, then the count
   adjustment; Q127: a heart0 increase is added on top of the changed hearts).
   Rust has this inline inside `effective_need_heart`
   (stats_pipeline.rs:221-251) and `need_satisfied` reaches it by CALLING
   `effective_need_heart` rather than repeating the two loops
   (stats_pipeline.rs:264). This helper is that single definition; both C
   entry points below go through it so the two cannot drift apart the way the
   hand-rolled copies did. `mods` == NULL / card out of range is Rust's
   `need_heart_modifiers.get(&card_id)` returning None.

   Rule 9.9.1.4 applies every set-to-value effect before Rule 9.9.1.5 applies
   the additive ones, which is the order of the two loops below. */
static void sp_apply_need_mods(const RbMods *mods, int card_id, int out[8]) {
    if (!mods || card_id < 0 || card_id >= RB_MAX_CARD_IDS) return;

    for (int color = 0; color < 8; color++) {
        RbModifierEntry entry = rb_modmap_val(&mods->need_heart, rb_modkey2(card_id, color));
        if (entry.set != 0) out[color] = rb_saturate_u8(entry.set);
    }
    for (int color = 0; color < 8; color++) {
        RbModifierEntry entry = rb_modmap_val(&mods->need_heart, rb_modkey2(card_id, color));
        if (entry.add != 0) out[color] = rb_saturate_u8(out[color] + entry.add);
    }
}

/* Rule 2.11.1: need hearts are what a live must meet to succeed (2.11.3 is
   the check); this builds the 9.9.1-layered value that check consumes. */
static int sp_effective_need_heart(const GameState *g, int card_id, int out[8]) {
    if (!sp_card_need_hearts(card_id, out)) return 0;
    if (!g) return 1;
    /* Rust: `if base.hearts.is_empty() { return Some(base.clone()); }`
       (stats_pipeline.rs:210-212) — an EMPTY printed need is returned
       untouched and the per-colour modifiers are never applied. Without this
       arm a card whose need decodes to all-zero buckets but still carries
       `num_need != 0` would be handed to need_heart_modifiers and come back
       demanding hearts Rust never asks for. */
    if (!sp_any_hearts(out)) return 1;

    sp_apply_need_mods(&g->mods, card_id, out);
    return 1;
}

/* Rule 9.9.1.1: the printed base is the baseline; the heart copy redefines it
   (9.9.1.3 class) and the colour multiplier converts it; Rule 9.9.1.4:
   heart_override sets the information outright; Rule 9.9.1.5: additive
   modifiers are applied on top by the callers (Q195: the set-to-value effect
   applies first, then the additive one). */
void rb_member_original_hearts(const RbMods *mods, int card_id, int out[8]) {
    rb_member_original_hearts_ex(mods, card_id, out, -1);
}

/* Variant with one override suppressed: `no_heart_color_from_choice` must not
   let the activating card's own specify_heart_color bookkeeping close the
   printed absence gate (Rust clones mods.heart_override and removes the
   activating card's entry before the scan — condition/mod.rs:410-420). */
void rb_member_original_hearts_ex(const RbMods *mods, int card_id, int out[8],
                                  int suppress_override_cid) {
    memset(out, 0, 8 * sizeof(int));
    if (card_id < 0 || card_id >= RB_MAX_CARD_IDS) return;
    if (card_id == suppress_override_cid) {
        /* Re-derive without the set-layer override: base (possibly copied),
           then the colour multiplier — the same shape minus the override. */
        int copy_src = mods ? rb_si16_get(&mods->heart_copy, card_id, -1) : -1;
        int source_id = copy_src >= 0 ? copy_src : card_id;
        sp_card_base_hearts(source_id, out);
        int mult_color = mods ? rb_si16_get(&mods->heart_multiplier, card_id, -1) : -1;
        if (mult_color >= 0) {
            int color = sp_heart_index((uint8_t)mult_color);
            int total = 0;
            for (int i = 0; i < 8; i++) total += out[i];
            memset(out, 0, 8 * sizeof(int));
            if (color >= 0 && color < 8) out[color] = total;
        }
        return;
    }

    /* Rust keys both maps by HeartColor and only narrows to a bucket when a
       CONSUMER asks for one (stats_pipeline.rs:30-34 set-layer, :51-55
       multiplier, :158-162 member_heart_detail). The C port has to pick the
       bucket here, so it has to pick the one HeartColor::index() would:
       heart00..06 -> 0..6, "all" -> 7, and b_all / draw / score -> 0
       (card.rs heart_color_table!). The old `< 8` guard DROPPED a set-to-N of
       any out-of-band colour and fell through to the printed base hearts
       instead, which is not what Rust does. */
    int override_color = mods ? rb_si16_get(&mods->heart_color_override, card_id, -1) : -1;
    if (override_color >= 0) {
        int idx = sp_heart_index((uint8_t)override_color);
        if (idx >= 0 && idx < 8)
            out[idx] += rb_si16_get(&mods->heart_override_count, card_id, 0);
        return;
    }

    int copy_src = mods ? rb_si16_get(&mods->heart_copy, card_id, -1) : -1;
    int source_id = copy_src >= 0 ? copy_src : card_id;
    sp_card_base_hearts(source_id, out);

    int mult_color = mods ? rb_si16_get(&mods->heart_multiplier, card_id, -1) : -1;
    if (mult_color >= 0) {
        int color = sp_heart_index((uint8_t)mult_color);
        int total = 0;
        for (int i = 0; i < 8; i++) total += out[i];
        memset(out, 0, 8 * sizeof(int));
        /* Orange narrows to index 8, outside the pool: Rust keeps it in the
           HeartMap but every [u8;8] consumer drops it (cheer.rs idx < 8). */
        if (color >= 0 && color < 8) out[color] = total;
    }
}

/* Rule 9.9.1.5.1: adding or subtracting a heart count is the additive layer,
   applied after every set-to-value effect (Rule 9.9.1.4). */
void rb_apply_additive_heart_mods(int hearts[8], const RbModifierEntry *mods) {
    if (!mods) return;
    for (int color = 0; color < 8; color++) {
        int delta = rb_modifier_total(mods[color]);
        if (delta == 0) continue;
        int value = rb_saturate_u8(hearts[color] + delta);
        hearts[color] = value > 0 ? value : 0;
    }
}

/* Rule 2.8.2: blade is the number of blade icons; Rule 9.9.1.4: a non-zero
   set replaces the printed blade, otherwise Rule 9.9.1.5 adds the modifier. */
void rb_effective_blade_parts(RbModifierEntry entry, int printed_blade,
                              int *base, int *additive) {
    if (!base || !additive) return;
    if (entry.set != 0) {
        *base = rb_saturate_u8(rb_modifier_total(entry));
        *additive = 0;
        return;
    }
    *base = printed_blade;
    *additive = rb_saturate_u8(rb_modifier_total(entry));
}

/* Rule 2.9.1: member hearts feed the live success check; base_arr is the
   9.9.1.1-9.9.1.4 result and bonus_arr the 9.9.1.5 additive modifiers. */
void rb_member_heart_detail(const RbMods *mods, int card_id,
                            uint8_t base_arr[8], uint8_t bonus_arr[8]) {
    if (!base_arr || !bonus_arr) return;

    int base[8];
    rb_member_original_hearts(mods, card_id, base);
    for (int i = 0; i < 8; i++) {
        base_arr[i] = (uint8_t)rb_saturate_u8(base[i]);
    }

    memset(bonus_arr, 0, 8 * sizeof(uint8_t));
    if (!mods || card_id < 0 || card_id >= RB_MAX_CARD_IDS) {
        sp_debug_hearts("HEART_DETAIL_BASE", card_id, base);
        return;
    }
    for (int color = 0; color < 8; color++) {
        int total = rb_modifier_total(rb_modmap_val(&mods->heart, rb_modkey2(card_id, color)));
        if (total > 0) {
            bonus_arr[color] = (uint8_t)rb_saturate_u8(bonus_arr[color] + total);
        }
    }
    sp_debug_hearts("HEART_DETAIL_BASE", card_id, base);
}

/* Rule 2.8.2: blade is the number of blade icons; the set/additive split
   follows the 9.9.1.4/9.9.1.5 layers. */
int rb_effective_blade(int card_id, RbModifierEntry entry) {
    int printed = 0;
    Card card;
    if (card_id >= 0 && card_id < RB_MAX_CARD_IDS &&
        rb_decode_card_by_index((uint32_t)card_id, &card)) {
        printed = card.blade;
        rb_free_card(&card);
    }
    if (entry.set != 0) return rb_saturate_u8(rb_modifier_total(entry));
    return rb_saturate_u8(printed + rb_modifier_total(entry));
}

void rb_effective_need_heart(const GameState *g, int live_cid, int out[8]) {
    if (!out) return;
    sp_effective_need_heart(g, live_cid, out);
    sp_debug_hearts("NEED_HEART_PIPELINE", live_cid, out);
}

/* Rule 8.3.16.1: each live card's need hearts (2.11) are checked against the
   live owned hearts; Rule 2.11.3 defines when they are satisfied. */
int rb_need_satisfied(const int base_need[8], const int provided[8],
                      int card_id, const RbMods *mods) {
    if (!base_need) return 1;

    int effective[8];
    int zeros[8] = {0};
    if (!provided) provided = zeros;
    for (int i = 0; i < 8; i++) effective[i] = base_need[i];
    /* Rust: `effective_need_heart` returns the base UNTOUCHED when it is
       empty, then `need_satisfied` sees an empty `eff` and answers true
       (stats_pipeline.rs:210-212 + :266). That is the arm below. */
    if (!sp_any_hearts(effective)) return 1;

    sp_apply_need_mods(mods, card_id, effective);
    if (!sp_any_hearts(effective)) return 1;

    int result = rb_check_heart_requirement(effective, provided);
    if (rb_ability_debug_enabled()) {
        fprintf(stderr, "[NEED_CHECK] card=%d need=%d,%d,%d,%d,%d,%d,%d,%d -> %s\n",
                card_id, effective[0], effective[1], effective[2], effective[3],
                effective[4], effective[5], effective[6], effective[7],
                result ? "PASS" : "FAIL");
    }
    return result;
}

/* Rule 8.3.15: the live owned hearts are every member's heart icons plus the
   blade hearts of the yell cards in the resolution zone; this is the member
   half, summed slot by slot. */
void rb_stage_hearts_pipeline(const GameState *g, int pl, int out[8]) {
    if (!out) return;
    memset(out, 0, 8 * sizeof(int));
    if (!g || pl < 0 || pl > 1) return;

    for (int slot = 0; slot < RB_STAGE_SIZE; slot++) {
        int card_id = g->p[pl].stage[slot];
        if (card_id == RB_EMPTY_SLOT || card_id < 0 || card_id >= RB_MAX_CARD_IDS) continue;

        int hearts[8];
        rb_member_original_hearts(&g->mods, card_id, hearts);
        RbModifierEntry heart_row[8];
        for (int c = 0; c < 8; c++)
            heart_row[c] = rb_modmap_val(&g->mods.heart, rb_modkey2(card_id, c));
        rb_apply_additive_heart_mods(hearts, heart_row);
        sp_debug_hearts("HEART_PIPELINE", card_id, hearts);
        for (int color = 0; color < 8; color++) out[color] += hearts[color];
    }
}
