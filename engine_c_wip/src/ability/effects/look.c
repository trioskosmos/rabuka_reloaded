#include "rabuka_internal.h"
#include "move_internal.h"
#include <string.h>
#include <stdio.h>
#include <stdlib.h>

/* choice/choice_discard.c — 「N枚まで」 (max) flag of the current entry's
   select action (stage_discard.rs:565-584 printed_max). */
int choice_discard_printed_max(GameState *g);

/* Look/select pools — mirrors engine/src/ability/look.rs
   For portable core we keep two pools per player:
   looked_at (cards revealed by look_at) and selected (choice result).
   The host's SELECT_CARD choice picks from looked_at; looked_at_remaining
   goes to destination (usually discard or deck). Full keep_shuffle_under
   2-phase lands with the 20-fixture harness. */

/* Local scratch bound for look.c's per-call index arrays; the pool itself
   lives in an owned growable RbI16Vec and is not capped. */
#define MAX_LOOKED RB_MAX_ZONE
typedef struct { const char *wire; int kind; } RbLookWirePair;
static int look_wire_lookup(const char *s, const RbLookWirePair *t, int n, int miss) {
    if (!s) return miss;
    int lo = 0, hi = n - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        int cmp = strcmp(s, t[mid].wire);
        if (cmp == 0) return t[mid].kind;
        if (cmp < 0) hi = mid - 1; else lo = mid + 1;
    }
    return miss;
}
typedef RbLookPool LookPool;
/* R3e-3: all look.c transients now live on GameState.look_tx. */

static void look_pool_reset(LookPool *pool, int owner, const char *origin)
{
    rb_i16vec_clear(&pool->cards);
    pool->from_deck = 0;
    pool->owner = owner;
    pool->taken = 0;
    snprintf(pool->origin, sizeof(pool->origin), "%s",
             origin && *origin ? origin : "deck_top");
}

/* rb_order_prompt_begin lives in src/ability/choice/choice_position.c: it is the
 * SHARED body of BOTH deck-order producers (Rust move/mod.rs:2896-2927 for
 * move_cards, and move/mod.rs:3127-3157 for the look_and_select Finalize arm),
 * reached through rb_move_handle_order_selection -> choice.rs:2984-3055.
 * Declared in include/rabuka_internal.h. */

void rb_look_clear(GameState *g, int pl)
{
    if (pl < 0 || pl >= 2) return;
    look_pool_reset(&g->look_tx.pool[pl], pl, "deck_top");
}

/* or_card_types gate state (look.rs::handle_or_card_types) lives on
   GameState.look_tx (R3e-3); reset per LOOK so a previous ability's answer
   cannot disable the next gate. */

/* Provenance for the LookAndSelect `reveal=true` answer (rb_look_resume_indices
 * pushes the picked id into revealed_cards so a following cost_from_revealed
 * step can read it, while the card itself sits physically in hand). Rust tracks
 * this with revealed_card_meta's RevealType; the C has no meta array, so this
 * ledger carries just enough to let a later source="revealed_cards" move
 * remove the stale hand copy instead of duplicating it (soak seed 1353449473
 * decks=1/1 first=0 step=222 card 3088 in p2.hand AND p2.discard[8]).
 * Consumed once per taken id; cleared with the look subsystem on game reset. */

void rb_look_note_reveal_taken(GameState *g, int cid)
{
    if (!g || cid < 0) return;
    for (int i = 0; i < g->look_tx.reveal_ids.n; i++)
        if (g->look_tx.reveal_ids.v[i] == cid) return;
    rb_i16vec_push(&g->look_tx.reveal_ids, cid);
}

int rb_look_consume_reveal_taken(GameState *g, int cid)
{
    if (!g) return 0;
    for (int i = 0; i < g->look_tx.reveal_ids.n; i++) {
        if (g->look_tx.reveal_ids.v[i] != cid) continue;
        for (int j = i; j + 1 < g->look_tx.reveal_ids.n; j++)
            g->look_tx.reveal_ids.v[j] = g->look_tx.reveal_ids.v[j + 1];
        g->look_tx.reveal_ids.n--;
        return 1;
    }
    return 0;
}

/* R3e-3: put every look_tx field into its no-transaction value. Mirrors the old
   file-static initializers (select_discard = {-1,-1}, reveal_cost_limit = -1) so
   a fresh GameState (memset to 0) behaves identically. The parked effect slots
   (pending_select / reprompt_followup / or_parent) are non-owning views of
   arena-owned shallow roots created by look_park_select / look_park_followup /
   rb_look_set_or_parent, so reset only drops the pointers. */
static void rb_look_tx_reset(GameState *g)
{
    if (!g) return;
    rb_i16vec_free(&g->look_tx.pool[0].cards);
    rb_i16vec_free(&g->look_tx.pool[1].cards);
    rb_i16vec_free(&g->look_tx.reveal_ids);
    memset(&g->look_tx, 0, sizeof(g->look_tx));
    g->look_tx.select_discard[0] = -1;
    g->look_tx.select_discard[1] = -1;
    g->look_tx.reveal_cost_limit = -1;
}

void rb_look_reset_all(GameState *g)
{
    if (!g) return;
    /* P2 step 13: ONE no-transaction initializer for every look_tx field,
       then re-seed the two looked-at pools. Partial resets used to leave
       parked aliases (pending_select / reprompt_followup / or_parent) and
       offer flags behind across game resets. */
    rb_look_tx_reset(g);
    rb_look_clear(g, 0);
    rb_look_clear(g, 1);
}

int rb_look_from_deck(const GameState *g, int pl)
{
    return pl >= 0 && pl < 2 ? g->look_tx.pool[pl].from_deck : 0;
}

int rb_look_remove(GameState *g, int pl, int cid)
{
    if (pl < 0 || pl >= 2) return 0;
    LookPool *pool = &g->look_tx.pool[pl];
    for (int i = 0; i < pool->cards.n; i++) {
        if (pool->cards.v[i] != cid) continue;
        for (int k = i; k < pool->cards.n - 1; k++) pool->cards.v[k] = pool->cards.v[k + 1];
        pool->cards.n--;
        return 1;
    }
    return 0;
}

void rb_look_add(GameState *g, int pl, int cid)
{
    if (pl < 0 || pl >= 2) return;
    LookPool *pool = &g->look_tx.pool[pl];
    rb_i16vec_push(&pool->cards, cid);
}

int rb_looked_at_pool(const GameState *g, int pl, int *out_ids, int max)
{
    if (pl < 0 || pl >= 2 || max < 0 || (!out_ids && max > 0)) return 0;
    const LookPool *pool = &g->look_tx.pool[pl];
    int n = pool->cards.n < max ? pool->cards.n : max;
    for (int i = 0; i < n; i++) out_ids[i] = pool->cards.v[i];
    return n;
}



static const char *look_player_prefix(const GameState *g, int card_id)
{
    if (g && card_id >= 0) {
        for (int pl = 0; pl < 2; pl++) {
            const RbPlayer *P = &g->p[pl];
            for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->live.n; i++) if (P->live.v[i] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->hand.n; i++) if (P->hand.v[i] == card_id) return pl == 0 ? "P1" : "P2";
        }
    }
    return (g && g->active == 1) ? "P2" : "P1";
}

static const char *look_activating_card_name(const GameState *g, char *out, size_t out_sz)
{
    out[0] = '\0';
    if (!g || g->activating_card < 0) return out;
    Card c;
    if (rb_decode_card_by_index((uint32_t)g->activating_card, &c)) {
        if (c.name) strncpy(out, c.name, out_sz - 1);
        out[out_sz - 1] = '\0';
        rb_free_card(&c);
    }
    return out;
}

/* look.rs:1087-1094 / :891-898 — the 「確認 N枚」 and 「カード選択 N枚」 logs. */
static void look_push_look_log(const GameState *g, int count)
{
    char act[64];
    char line[160];
    look_activating_card_name(g, act, sizeof(act));
    snprintf(line, sizeof(line), "%s %s: \xE7\xA4\xBA\xE8\xAA\x8D %d\xE6\x9E\x9A",
             look_player_prefix(g, g ? g->activating_card : -1), act, count);
    rb_log_push_verdict(line, "rule_log", 1);
}

/* ── or_card_types (look.rs::handle_or_card_types) ──────────────────────────
   Rust parks `ConditionalChoice::Str` on the queue entry so the re-executed
   effect reads the answer back. `RbQueueEntry` has no such field, so the port
   keeps the issued-gate marker and the resolved answer in this file; the answer
   itself arrives as `queue.choice_result`, which choice.c sets from the picked
   index before dispatching (choice.c:3992). */
/* look.rs::handle_or_card_types answer path: record the chosen type. */
void rb_look_record_or_answer(GameState *g, const char *t) {
    if (!t || !*t) return;
    snprintf(g->look_tx.or_answer, sizeof g->look_tx.or_answer, "%s", t);
    g->look_tx.or_gate_issued = 0;
}
const char *rb_look_or_answer(const GameState *g) {
    return g->look_tx.or_answer[0] ? g->look_tx.or_answer : NULL;
}
/* Drain-end lifecycle of the or_card_types carrier (P2 step 13). Rust's
   entry.conditional_choice dies with the resolved entry; keep the field
   writes owned by look.c instead of scattering them in game_state_abilities.c. */
void rb_look_clear_or_gate(GameState *g)
{
    if (!g || !g->look_tx.or_answer[0]) return;
    g->look_tx.or_answer[0] = '\0';
    g->look_tx.or_parent = NULL;
    g->look_tx.or_gate_issued = 0;
}

/* Split the comma-separated `or_card_types` extra (defined after
   look_split_list). */

/* Defined further down (they need the look_* filter helpers); forward-declared
   so the earlier executors can reuse them. */
static int look_filter_matches(const GameState *g, const AbilityEffect *effect, int cid);
static int look_group_list_matches(int cid, const char *group_list);
static int look_select_matches(GameState *g, const AbilityEffect *select, int cid);
/* The select effect behind the currently-offered looked_at pool, and the
   look_and_select follow-up that has to outlive a multi-pick re-prompt. Both
   are parked at OFFER time because choice.c clears queue.resume_eff and
   consumes queue.resume_after_look on the first resume.

   OWNERSHIP (slice 3 + P1 shallow roots): both slots hold shallow arena roots
   created by look_park_select / look_park_followup. Strings, children and
   extras stay owned by the immutable ability tree or by an arena deep root
   (both outlive the resolution); only the node is copied so the parked slot
   and resume_eff / resume_after_look share ONE arena-owned shallow root.
   tests/test_alias_ownership.c pins this topology. */
/* R3e-3: parked slots live on GameState.look_tx.pending_select /
   reprompt_followup. */
/* select_action facts CAPTURED when the looked-at prompt is offered.

   The answer path may outlive the producer's tree, so re-reading the parked
   node's extras at answer time is not reliable: measured on PL!S-pb1-008-P＋
   the key "discard_remaining" read back as "discard_remainin\xd0" on the
   all-but-one-declined answer, and the unkept remainder went back to the deck
   instead of the waitroom (rust twin
   engine/tests/test_modules/effects/choice/target_player/
   chosen_player_look_two_reorder_discard_test.rs expects the waitroom to keep
   it). Rust's handle_select_cards_looked_at reads `select_action` from the
   resolver's OWNED executing context for the whole resolution
   (handlers.rs:817-835), so the C captures the same two values at OFFER time.
   Tri-state -1 = absent, matching Rust's Option<bool>. */
/* R3e-3: select facts live on GameState.look_tx.select_discard/remainder. */
static void look_capture_select_facts(GameState *g, int owner, const AbilityEffect *sel)
{
    if (owner < 0 || owner >= 2) return;
    int dr_has = rbe_discard_remaining_has(sel);
    int dr_val = rbe_discard_remaining_int(sel);
    g->look_tx.select_discard[owner] = dr_has ? (dr_val != 0) : -1;
    const char *rd = rbe_remainder_destination_str(sel);
    snprintf(g->look_tx.select_remainder[owner],
             sizeof g->look_tx.select_remainder[owner], "%s", rd ? rd : "");
}
/* Set only by the looked-at SELECT offers (GameState.look_tx.pool_select_offered).
   rb_effect_select / _select_cards also drive rb_look_resume_indices (with a
   hand pool), and must not inherit a looked-at select's re-prompt state. */
static void look_discard_unmatched(GameState *g, int owner, AbilityEffect *select,
                                   AbilityEffect *parent);
static const char *look_filter_card_type(const AbilityEffect *effect);

/* ── the parked slots: arena-owned shallow roots (see ownership note above) ──
   The parked slot and resume_eff / resume_after_look share ONE shallow root;
   strings, children and extras remain owned by the immutable ability tree or
   an arena deep root, so no recursive clone is needed. A failed allocation
   leaves the slot NULL (never an alias into a transient node). */
static AbilityEffect *look_park_select(GameState *g, const AbilityEffect *src)
{
    if (!g) return NULL;
    AbilityEffect *copy = src ? rb_effect_arena_borrow(g, src) : NULL;
    g->look_tx.pending_select = copy;
    return copy;
}

/* Park a shallow arena root of the look_and_select follow-up. */
static AbilityEffect *look_park_followup(GameState *g, const AbilityEffect *src)
{
    if (!g) return NULL;
    AbilityEffect *copy = src ? rb_effect_arena_borrow(g, src) : NULL;
    g->look_tx.reprompt_followup = copy;
    return copy;
}

/* Park a shallow arena root of the look_and_select parent for the
   or_card_types gate answer (shared with draw.c / move.c select producers). */
void rb_look_set_or_parent(GameState *g, const AbilityEffect *e)
{
    if (!g) return;
    g->look_tx.or_parent = e ? rb_effect_arena_borrow(g, e) : NULL;
}

/* The consumer's half. Clears the view; the arena owns the shallow root (and
   resume_eff may still share it), so this never frees. */
static void look_clear_select(GameState *g)
{
    g->look_tx.pending_select = NULL;
}
/* P2 step 13: the offer-lifetime pair (parked select view + looked_at offer
   flag) always ends together on the answer/exhaustion paths. ONE helper makes
   that invariant explicit instead of seven copy-pasted clear pairs. */
static void look_end_offer(GameState *g)
{
    look_clear_select(g);
    g->look_tx.pool_select_offered = 0;
}

/* ── READ-ONLY parked-slot diagnostics ─────────────────────────────────────
   Two accessors and nothing else. They exist so the alias-class probe
   (tools/alias_probe.c, linked with -Wl,--wrap) and the ownership regression
   test (tests/test_alias_ownership.c) can ASSERT on what is parked instead of
   inferring it. Before these, `static` meant no linker could name either slot,
   which is part of why the class went unmeasured for as long as it did.
   Read-only by contract: writing through the returned pointer would make it
   an alias again, which is the defect. */
const AbilityEffect *rb_look_slot_pending_select(const GameState *g)    { return g->look_tx.pending_select; }
const AbilityEffect *rb_look_slot_reprompt_followup(const GameState *g) { return g->look_tx.reprompt_followup; }

static int look_target_player(const GameState *g, int actor, const AbilityEffect *effect)
{
    (void)g;
    int who = actor;
    if (effect) {
        /* util.rs::target_player_index(target, ability_master_id) — resolve
           "self"/"opponent"/"p1"/"p2" against the ability OWNER. The old body
           overwrote the owner with g->queue.actor whenever it was 0/1, and that
           field is the answering/stale seat (0) while draining the opponent's
           live-success entry: P2's look_and_select consumed P1's deck. */
        int seat = rb_target_player_index(rb_effect_target_name(effect),
                                          actor == 0 ? "p1" : "p2");
        if (seat >= 0) who = seat;
    }
    if (who < 0 || who >= 2) who = 0;
    return who;
}

/* Rule 4.8.2: the main deck is a non-public zone whose card ORDER is
   managed, so "top" is the first slot of the bag and "bottom" (below) the
   last. */
static int look_take_top(RbBag *bag)
{
    return rb_bag_remove_at(bag, 0);
}

static int look_take_bottom(RbBag *bag)
{
    if (!bag || bag->n <= 0) return -1;
    return bag->v[--bag->n];
}

static void look_append(LookPool *pool, int cid)
{
    rb_i16vec_push(&pool->cards, cid);
}

/* Split a comma-separated wire list ("heart04,heart05" / "Aqours,Liella!")
   into tokens. Mirrors how the Rust CardFilter reads its Vec<String> fields. */
static int look_split_list(const char *value, const char **out, int max, char *buffer, size_t cap)
{
    int n = 0;
    if (!value || !*value || !out || max <= 0) return 0;
    snprintf(buffer, cap, "%s", value);
    char *token = strtok(buffer, ",");
    while (token && n < max) {
        out[n++] = token;
        token = strtok(NULL, ",");
    }
    return n;
}

/* Split the comma-separated `or_card_types` extra. */
static int look_or_card_types(const AbilityEffect *effect, const char **out, int max,
                              char *buffer, size_t cap)
{
    return look_split_list(rbe_or_card_types_str(effect), out, max, buffer, cap);
}

/* look.rs::filter_select_candidates (look.rs:443-465) — the card-type plus
   heart-colour gate shared by the looked_at arms of reveal and select.
   An absent/empty filter accepts everything. */
static int look_reveal_candidate_ok(const AbilityEffect *effect, int cid, const char *card_type)
{
    if (card_type && *card_type && !rb_card_matches_type(cid, card_type)) return 0;
    const char *heart = rbe_heart_colors_str(effect);
    if (!heart) heart = rbe_heart_color_str(effect);
    if (!heart || !*heart) return 1;
    const char *colors[8];
    char buffer[192];
    int n_colors = look_split_list(heart, colors, 8, buffer, sizeof(buffer));
    if (n_colors <= 0) return 1;
    int require_all = rbe_require_all_heart_colors_bool(effect);
    return require_all ? rb_card_matches_all_heart_colors(cid, colors, n_colors)
                       : rb_card_matches_heart_colors(cid, colors, n_colors);
}

static void look_record_revealed(GameState *g, int owner, const int *cards, int n)
{
    if (!g) return;
    for (int i = 0; i < n; i++) rb_revealed_push_owner(g, cards[i], RB_REVEAL_ABILITY, owner);
}

static int look_at_fetch(GameState *g, int actor, AbilityEffect *effect)
{
    if (!g || !effect) return 0;
    int who = look_target_player(g, actor, effect);
    RbPlayer *player = &g->p[who];
    const char *source = rb_effect_source_str(effect) && *rb_effect_source_str(effect) ? rb_effect_source_str(effect) : "deck";
    int count = rb_effect_count(g, who, -1, effect, g->last_draw_count);
    if (count < 0) count = 0;
    if (rbe_all_bool(effect)) count = RB_MAX_ZONE;
    LookPool *pool = &g->look_tx.pool[who];
    int deck_source = rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP) ||
                      rb_core_zone_is(source, RB_CORE_ZONE_DECK_BOTTOM);
    look_pool_reset(pool, who, source);
    pool->from_deck = deck_source;
    if (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP)) {
        /* Rule 5.7.1: 「メインデッキ置き場を上から（数値）枚見る」 lets the
           player know the information of those cards; it does not move them
           to another zone by itself -- the pool is consumed by whatever the
           ability does next. Rule 4.8.3: several cards moved out of the main
           deck are moved one at a time (the loop below). */
        int initial = player->deck.n;
        int take = initial < count ? initial : count;
        for (int i = 0; i < take; i++) look_append(pool, look_take_top(&player->deck));
        if (pool->cards.n < count && player->deck.n == 0 && player->discard.n > 0) {
            /* Rule 10.2.2.2: a "look at N" instruction with fewer than N cards
               in the main deck triggers a refresh (Rule 10.2.1: it interrupts
               the instruction, which then continues with the remaining
               cards).
               Q85: the official procedure is look at what is there, refresh,
               then look at the rest. */
            rb_player_refresh(g, who);
            int remaining = count - pool->cards.n;
            take = player->deck.n < remaining ? player->deck.n : remaining;
            for (int i = 0; i < take; i++) look_append(pool, look_take_top(&player->deck));
        }
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DECK_BOTTOM)) {
        int take = player->deck.n < count ? player->deck.n : count;
        if (take > MAX_LOOKED) take = MAX_LOOKED;
        int taken[MAX_LOOKED];
        for (int i = 0; i < take; i++) taken[i] = look_take_bottom(&player->deck);
        for (int i = take - 1; i >= 0; i--) look_append(pool, taken[i]);
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_HAND)) {
        for (int i = 0; i < player->hand.n && i < count; i++) look_append(pool, player->hand.v[i]);
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(source, RB_CORE_ZONE_WAITROOM)) {
        for (int i = 0; i < player->discard.n && i < count; i++) look_append(pool, player->discard.v[i]);
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_STAGE)) {
        for (int i = 0; i < RB_STAGE_SIZE && i < count; i++)
            if (player->stage[i] != RB_EMPTY_SLOT) look_append(pool, player->stage[i]);
    }
    return pool->cards.n;
}

/* look.rs:1055-1096 — execute_look_at FILLS gs.looked_at_cards, records
 * `carried.looked_at_origin` and returns Ok(()). It opens NO Choice: the ONLY
 * prompt it can raise is maybe_offer_look_cost_gate (look.rs:995-1013), an
 * OptionalCost skip gate, and only when the effect carries `optional` —
 * MEASURED 0 of 200 look_at nodes on this corpus. 見る informs (rule 5.7), so
 * the prompt the player answers belongs to whatever CONSUMES the pool; for
 * 「3枚見て好きな順番でデッキの上に置く」 that is the deck-order SelectTarget
 * (move/mod.rs:1915-1932, raised at :2272), never a card pick over the freshly
 * revealed pool.
 *
 * This body used to emit SelectCard{zone:"looked_at", count} and PARK the queue,
 * which is why a `sequential` whose step 0 was a look_at never reached step 1
 * (MEASURED 15 such steps). The pool fill and the origin recording both already
 * happen in look_at_fetch -> look_pool_reset (:359), which is the C's
 * `carried.looked_at_origin`, so only the emit + park block goes. */
void rb_effect_look_at(GameState *g, int actor, AbilityEffect *e)
{
    int who = look_target_player(g, actor, e);
    int count = look_at_fetch(g, actor, e);
    if (count <= 0) return;
    look_push_look_log(g, count);
    g->queue.pending.look_owner = who;
    look_end_offer(g);
}

void rb_effect_select_cards(GameState *g, int actor, AbilityEffect *e){
    /* If we have a looked_at pool, the choice is from it; otherwise from hand */
    int who = actor;
    if(e->target && rb_target_player_is(e->target, RB_TARGET_OPPONENT)) who=actor^1;
    LookPool *lp=&g->look_tx.pool[who];
    const char *zone = lp->cards.n>0 ? "looked_at" : (rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand");
    const char *ctype=NULL;
    { const char *rb_xv = rbe_card_type_str(e); if (rbe_card_type_has(e)) ctype=rb_xv; }
    int cnt=e->count>=0?e->count:1;
    /* Rust execute_select (look.rs:761-798) with source="revealed_cards":
       the candidate pool is gs.revealed_cards, narrowed by the effect's
       filter, and the prompt keeps zone "revealed_cards". Its answer runs
       handle_revealed_cards_selection (select_card.rs:877-959), which
       physically transfers the pick (move_from_revealed -> take from any
       zone + destination) and REMOVES it from revealed_cards. The C fell
       through to the looked_at pool the preceding deck reveal had filled
       (g_look), so the answer ran the looked_at finalize instead: it put the
       card into hand without purging revealed_cards, and the ability's own
       following move_cards source=revealed_cards all=true then took the same
       card again and placed it in discard (soak seed 1353449473 decks=1/0
       first=0 step=626, card 3011 in p1.hand and p1.discard[12]).
       Q300: never filter revealed_cards IN PLACE -- the matching indices are
       computed and handed to the Choice as filtered_indices, so a later
       「公開した残りのカードを控え室に置く」 leg still sees every card. */
    if (rb_effect_source_str(e) && rb_core_zone_is(rb_effect_source_str(e), RB_CORE_ZONE_REVEALED_CARDS)) {
        int matching[RB_MAX_ZONE];
        int n_matching = 0;
        for (int i = 0; i < g->revealed.n && n_matching < RB_MAX_ZONE; i++)
            if (look_select_matches(g, e, g->revealed.v[i].card))
                matching[n_matching++] = i;
        /* look.rs:998-1027: the revealed_cards select always builds the
           Choice; max_select = available for optional/any_number else
           count.min(available), allow_skip = optional || any_number ||
           available == 0. Returning early on zero matches skipped the
           skippable SelectCard:0 prompt entirely (maki_bp6 no-μ's). */
        int any_number = rbe_any_number_bool(e);
        int optional = e->is_optional || rbe_max_bool(e);
        if (optional || any_number) cnt = n_matching;
        else if (cnt > n_matching) cnt = n_matching;
        int allow_skip = (optional || any_number || n_matching == 0) ? 1 : 0;
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "revealed_cards", ctype, cnt,
                       allow_skip, NULL);
        rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_i16vec_assign_int(&g->queue.pending.filtered_indices, matching, n_matching);
        rb_choice_set_str(&g->queue.pending.filter_group, NULL);
        g->queue.pending.filter_heart = -1;
        const char *grp = rbe_group_names_str(e);
        if (grp) rb_choice_set_str(&g->queue.pending.filter_group, grp);
        rb_resolver_set_filter_group(g, rb_cstr(g->queue.pending.filter_group));
        rb_resolver_set_filter_heart(g, g->queue.pending.filter_heart);
        {           rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2"); }
        /* mode 0: the generic SelectCard dispatch in rb_resume_with_choice_indices_impl
           reaches rb_resolver_handle_select_card's zone=="revealed_cards" arm
           (choice.c:2899), which calls handle_revealed_cards_selection. Mode 2
           is the looked_at finalize and would route the answer through
           rb_look_resume_indices instead (no physical move, no revealed_cards
           removal). */
        rb_resolver_set_resume_eff(g, e); g->queue.pending.is_select_action = 1;
        /* The answer handler reads the destination from resume_eff first and
           resume_move_destination second (choice.c:3787-3797); resume_eff is
           already cleared by the time it runs, so park the select action's
           destination (JSON "hand") in the persistent slot. Without it the
           handler fell back to "waitroom" (parity_cost_and_effect O2: the
           recovered μ's card never reached the hand). */
        if (rb_effect_dest_str(e) && rb_effect_dest_str(e)[0])
            rb_resolver_set_move_destination(g, rb_effect_dest_str(e));
        else
            rb_resolver_set_move_destination(g, NULL);
        /* Rust's handle_revealed_cards_selection reads `executing` (the select
           action) for `discard_remaining`; the parked resume_eff is gone by
           answer time, so carry it on the prompt (0=absent, 1=false, 2=true). */
        g->queue.pending.reveal_discard_remaining =
            rbe_discard_remaining_has(e) ? (rbe_discard_remaining_int(e) ? 2 : 1) : 0;
        g->look_tx.pool_select_offered = 0;
        
        if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, actor);
        return;
    }
    /* Heart-color selection (C-port prompt shape: "pick a heart colour", not a
       card pick). Rust's execute_select_cards has no such branch, so the
       looked_at matching / clamping below deliberately does not apply here. */
    int has_heart_color = RBE_ANY_HAS_2(e, heart_color, heart_colors);
    if (!has_heart_color) {
        /* look.rs:753-820 — keep every looked-at card, but restrict the
           selectable indices to those passing the filter, and clamp the
           offered count to the matching count. */
        int matching[MAX_LOOKED];
        int n_matching = 0;
        for (int i = 0; i < lp->cards.n && n_matching < MAX_LOOKED; i++)
            if (look_select_matches(g, e, lp->cards.v[i])) matching[n_matching++] = i;
        if (n_matching == 0) {
            /* look.rs:804-812 — nothing matched: discard the pool, offer
               nothing, and return. */
            look_discard_unmatched(g, who, e, NULL);
            return;
        }
        int any_number = rbe_any_number_bool(e);
        if (any_number) cnt = n_matching;
        else if (cnt > n_matching) cnt = n_matching;
        if (cnt <= 0) return;
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, zone, ctype, cnt,
                       e->is_optional?1:0, NULL);
        rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_i16vec_assign_int(&g->queue.pending.filtered_indices, matching, n_matching);
        /* Snapshot the SelectionContext so rb_look_resume can re-validate the
           pick after the pending choice is cleared. Without this the resume
           would inherit a stale resume_filter_heart (0 = heart00) and reject
           every card. */
        rb_choice_set_str(&g->queue.pending.filter_group, NULL);
        g->queue.pending.filter_heart = -1;
        const char *grp = rbe_group_names_str(e);
        if (grp) rb_choice_set_str(&g->queue.pending.filter_group, grp);
        rb_resolver_set_filter_group(g, rb_cstr(g->queue.pending.filter_group));
        rb_resolver_set_filter_heart(g, g->queue.pending.filter_heart);
        /* Rust's execute_effect always runs attached to a queue entry
           (queue.rs:311-409); the skip-chain test reaches this park with
           n_entries == 0, and then the resumed entry cannot be marked
           effect_started (choice/mod.rs:133-136). */
        {           rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2"); }
        g->queue.pending.resume_route = RB_RESUME_LOOK_POOL;
        AbilityEffect *parked = look_park_select(g, e);
        rb_resolver_set_resume_eff(g, parked);
        g->queue.pending.is_select_action = 1;
        g->look_tx.pool_select_offered = 0;
        
        if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, actor);
        return;
    }
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, zone, ctype, cnt, e->is_optional?1:0, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    /* SelectionContext filter (ability/choice.rs): narrow the valid pool to a
        group and/or heart color so a host UI / test picks a legal card. */
    rb_choice_set_str(&g->queue.pending.filter_group, NULL);
    g->queue.pending.filter_heart = -1;
    { const char *v = rbe_group_names_str(e);
      if (v) rb_choice_set_str(&g->queue.pending.filter_group, v); }
    { const char *hc = rbe_heart_colors_str(e);
      if (hc) g->queue.pending.filter_heart = rb_heart_name_to_index(hc); }
    /* snapshot the filter so rb_look_resume can validate after the pending choice is cleared */
    rb_resolver_set_filter_group(g, rb_cstr(g->queue.pending.filter_group));
    rb_resolver_set_filter_heart(g, g->queue.pending.filter_heart);
    /* Heart-color selection (mirrors Rust execute_choice → conditional_choice =
        Str(color)). A select with a heart_color extra is a "pick a heart color"
        prompt; stash the chosen color so the following gain_resource applies it.
        Route it through the default resume branch (mode 0) so the parent's later
        siblings (the gain) run after the choice resolves — NOT the card-select
        look/keep path (mode 2). */
    g->queue.selected_heart_color = -1;
    { const char *rb_xv = RBE_ANY_STR_2(e, heart_color, heart_colors);
      if (RBE_ANY_HAS_2(e, heart_color, heart_colors) && rb_xv) {
            int col = rb_heart_name_to_index(rb_xv);
            if (col >= 0) g->queue.selected_heart_color = col;
        } }
    g->queue.pending.is_select_action = 0;
    rb_resolver_set_resume_eff(g, e);  if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, actor);
}

/* Called when host resumes SELECT_CARD — move chosen card to destination.
   Mirrors engine/src/ability/look.rs keep_shuffle_under: cards that came
   from the deck and were NOT kept are shuffled back into the owner's deck
   (under), not discarded; hand-sourced cards return to hand; the rest go to
   the destination / discard. */
static int look_card_allowed(const GameState *g, int cid)
{
    if (!g) return 0;
    if (g->queue.pending.is_select_action && rb_resolver_resume_eff(g)) {
        /* util.rs:1509-1532 re-checks the whole CardFilter on the answer; the
           old port reduced it to ONE group token plus ONE heart colour, so a
           comma-list heart_colors collapsed to heart00 and rejected every pick
           (nothing reached hand, everything went to the waitroom). The pool was
           already narrowed by the same filter when it was offered, so re-running
           it here is the faithful check. */
        return look_filter_matches(g, rb_resolver_resume_eff(g), cid);
    }
    if (rb_resolver_filter_group(g)[0] &&
        !look_group_list_matches(cid, rb_resolver_filter_group(g))) return 0;
    if (rb_resolver_filter_heart(g) < 0) return 1;
    Card card;
    if (!rb_decode_card_by_index((uint32_t)cid, &card)) return 0;
    int found = 0;
    for (int i = 0; i < card.n_hearts; i++)
        if (card.heart_color[i] == rb_resolver_filter_heart(g)) found = 1;
    rb_free_card(&card);
    return found;
}

static void look_remove_origin_card(RbPlayer *player, const char *origin, int cid)
{
    if (!player || !origin) return;
    RbBag *bag = NULL;
    /* A deck reveal (rb_effect_reveal) PEEKS the top N deck cards into the
       looked pool WITHOUT draining the deck (pool->from_deck == 0). When a
       look_resume_indices take or remainder flush pulls one of those cards
       out, its deck copy must be removed or it is duplicated (measured:
       seed 1353449473 decks=1/1 first=1 step=819, card 3096 in p2.hand and
       p2.deck[0]). look_at_fetch pools set from_deck=1 and already drained
       the deck, so they skip origin removal entirely. */
    int origin_zone = rb_core_zone_from_str(origin);
    if (origin_zone < 0) origin_zone = rb_per_unit_zone_from_str(origin);
    if (origin_zone == RB_CORE_ZONE_DECK || origin_zone == RB_CORE_ZONE_DECK_TOP ||
        origin_zone == RB_CORE_ZONE_DECK_BOTTOM) bag = &player->deck;
    else if (origin_zone == RB_CORE_ZONE_HAND) bag = &player->hand;
    else if (origin_zone == RB_CORE_ZONE_DISCARD || origin_zone == RB_CORE_ZONE_WAITROOM) bag = &player->discard;
    else if (origin_zone == RB_CORE_ZONE_LIVE_CARD_ZONE) bag = &player->live;
    else if (origin_zone == RB_CORE_ZONE_SUCCESS_LIVE_ZONE) bag = &player->success;
    if (bag) {
        for (int i = 0; i < bag->n; i++) {
            if (bag->v[i] != cid) continue;
            rb_bag_remove_at(bag, i);
            return;
        }
    } else if (rb_core_zone_is(origin, RB_CORE_ZONE_STAGE)) {
        for (int i = 0; i < RB_STAGE_SIZE; i++) {
            if (player->stage[i] != cid) continue;
            player->stage[i] = RB_EMPTY_SLOT;
            player->stage_wait[i] = 0;
            return;
        }
    }
}

static void look_append_cards(RbBag *bag, const int *cards, int n)
{
    int want = rb_trace_card_id();
    if (want >= 0) {
        for (int i = 0; i < n; i++)
            if (cards[i] == want)
                RB_DEBUG_LOG( "[TRACE_CARD] look_append cid=%d bag_n=%d\n",
                        cards[i], bag ? bag->n : -1);
    }
    if (!bag) return;
    for (int i = 0; i < n; i++) rb_bag_push(bag, cards[i]);
}

static void look_prepend_cards(RbBag *bag, const int *cards, int n)
{
    rb_bag_prepend(bag, cards, n);
}

static void look_place_stage(GameState *g, RbPlayer *player, const int *cards, int n)
{
    if (!player) return;
    int seat = (int)(player - g->p);
    for (int i = 0; i < n; i++) rb_place_card_in_zone(g, seat, cards[i], "stage", -1);
}

/* ── multi-pick re-prompt (move/mod.rs:3184-3230) ──────────────────────────
   「最大N枚」 keeps offering the looked_at pool until the count is satisfied.
   g->look_tx.pending_select / g->look_tx.reprompt_followup are declared with the
   forward declarations above; see there why they cannot be read off the queue
   at resume time. */

/* max_select = any_number ? (taken + remaining) : the JSON count
   (move/mod.rs:3190-3194). */
static int look_select_max_count(const AbilityEffect *sel, int n_selected, int n_remainder)
{
    int json_count = sel && sel->count >= 0 ? sel->count : 1;
    return rbe_any_number_bool(sel) ? (n_selected + n_remainder) : json_count;
}

/* can_select_more && max_select > selected_count (move/mod.rs:3195-3207). */
/* Rule 9.6.3.1: a stated number must be selected as far as possible;
   Rule 9.6.3.1.1: 「～まで」 allows any number from 0 to N -- the two bounds
   the arithmetic below encodes. */
static int look_select_wants_more(GameState *g, const AbilityEffect *sel,
                                  int n_selected, int n_remainder)
{
    if (!sel) return 0;
    if (g) g->look_tx.reprompt_followup = g->queue.pending.after_look;
    int json_count = sel->count >= 0 ? sel->count : 1;
    int any_number = rbe_any_number_bool(sel);
    int is_max = rbe_max_bool(sel);
    int is_optional = sel->is_optional;
    int can_select_more = is_max || is_optional || any_number || json_count > n_selected;
    if (!can_select_more) return 0;
    return look_select_max_count(sel, n_selected, n_remainder) > n_selected;
}

/* Emit the looked_at SelectCard for a (re-)offered pool. */
static void look_emit_pool_choice(GameState *g, int owner, const AbilityEffect *sel,
                                  const int *filtered, int n_filtered,
                                  int offer, int allow_skip)
{
    /* NO re-capture here: a re-prompt of the SAME select action must not
       overwrite the facts captured at the initial offer with a later read of
       the (possibly stale) parked node. */
    const char *card_type = look_filter_card_type(sel);
    rb_emit_choice(g, owner, RB_CHOICE_SELECT_CARD, "looked_at", card_type,
                   offer, allow_skip, NULL);
    rb_i16vec_assign_int(&g->queue.pending.filtered_indices, filtered, n_filtered);
    const char *group = rbe_group_names_str(sel);
    if (!group) group = rbe_group_str(sel);
    rb_choice_set_str(&g->queue.pending.filter_group, NULL);
    rb_resolver_set_filter_group(g, group);
    if (group)
        rb_choice_set_str(&g->queue.pending.filter_group, group);
    const char *heart = rbe_heart_colors_str(sel);
    if (!heart) heart = rbe_heart_color_str(sel);
    int heart_color = -1;
    if (heart && *heart && !strchr(heart, ',')) heart_color = rb_parse_heart_color(heart);
    g->queue.pending.filter_heart = heart_color;
    rb_resolver_set_filter_heart(g, heart_color);
    if (rbe_cost_limit_has(sel)) {
        g->queue.pending.cost_limit = rbe_cost_limit_int(sel);
        const char *operator_text = rbe_cost_limit_operator_str(sel);
        if (!operator_text) operator_text = rbe_operation_str(sel);
        if (operator_text)
            rb_choice_set_str(&g->queue.pending.cost_limit_op, operator_text);
    }
    { char tpidbuf[16]; snprintf(tpidbuf, sizeof tpidbuf, "p%d", owner + 1);
      rb_choice_set_str(&g->queue.pending.target_player_id, tpidbuf); }
    /* move/source.rs:1499 — stash the numeric deck position while the select
       action is still live; the answer handler (move/handlers.rs:1055) has no
       effect context. */
    rb_resolver_set_move_deck_pos(g,
        rb_move_numeric_deck_pos(sel, rb_effect_dest_str(sel)));
    g->queue.pending.look_owner = owner;
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.pending.resume_route = RB_RESUME_LOOK_POOL;
    {
        AbilityEffect *parked = look_park_select(g, sel);
        rb_resolver_set_resume_eff(g, parked);
    }
    g->queue.pending.is_select_action = 1;
    g->look_tx.pool_select_offered = 1;
}

/* move/mod.rs:3070-3090 — 「1シリーズ1枚」 is validated BEFORE anything is
   removed: if the answer names more cards of one series than the printed
   per_group_count allows, the WHOLE answer is rejected and the pool is
   untouched. The C port had no per_group_count at all, so a same-series pair
   both reached the hand. */
/* move/mod.rs:3070-3090: an over-pick answer is rejected AS A WHOLE, the pool is
   untouched, and the Rust caller of resume_with_choice sees Err (the ability
   terminates). rb_look_resume_indices is a void entry point, so the rejection is
   reported to the resume dispatcher through this one-shot flag. */
/* answer_rejected lives on GameState.look_tx. */
int rb_look_take_answer_rejected(GameState *g)
{
    int r = g->look_tx.answer_rejected;
    g->look_tx.answer_rejected = 0;
    return r;
}

static const char *look_card_series_name(int cid)
{
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return NULL;
    const char *name = c.series_idx ? rb_card_string(c.series_idx) : NULL;
    rb_free_card(&c);
    return (name && *name) ? name : NULL;
}

static int look_series_count(const char *series, const int *cards, int n)
{
    int count = 0;
    if (!series) return 0;
    for (int i = 0; i < n; i++) {
        const char *s = look_card_series_name(cards[i]);
        if (s && !strcmp(s, series)) count++;
    }
    return count;
}

/* move/handlers.rs:901-924 — the cap is seeded from the cumulative tally of
   earlier answers of this look, then this answer's picks are added. */
static int look_per_group_ok(const int *selected, int n_selected, int max_per_group,
                             const int *prior, int n_prior)
{
    if (max_per_group <= 0) return 1;
    for (int i = 0; i < n_selected; i++) {
        const char *series = look_card_series_name(selected[i]);
        if (!series) continue;
        int count = look_series_count(series, prior, n_prior);
        for (int k = 0; k < n_selected; k++) {
            const char *sk = look_card_series_name(selected[k]);
            if (sk && !strcmp(sk, series)) count++;
        }
        if (count > max_per_group) return 0;
    }
    return 1;
}

void rb_look_resume_indices(GameState *g, int owner, const int *indices, int n_indices,
                            const char *destination, const char *remainder_destination,
                            int discard_remaining, int is_select)
{
    if (!g || owner < 0 || owner >= 2) return;
    /* The select-action facts captured at OFFER time (see
       g->look_tx.select_discard). Only for a looked-at pool offer -- a plain
       select over a hand/stage zone must not inherit them. */
    if (g->look_tx.pool_select_offered) {
        if (discard_remaining < 0) discard_remaining = g->look_tx.select_discard[owner];
        if ((!remainder_destination || !*remainder_destination) &&
            g->look_tx.select_remainder[owner][0])
            remainder_destination = g->look_tx.select_remainder[owner];
    }
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[LOOK_FACTS] owner=%d offered=%d dr=%d rem='%s' n_idx=%d\n",
                owner, g->look_tx.pool_select_offered, discard_remaining,
                remainder_destination ? remainder_destination : "-", n_indices);

    LookPool *pool = &g->look_tx.pool[owner];
    RbPlayer *player = &g->p[owner];
    int pending_zone_code = rb_core_zone_from_str(rb_cstr(g->queue.pending.zone));
    if (pool->cards.n == 0 && is_select) {
        /* selection.rs `narrow_selected_pool` — a select over the
           SelectedCards zone narrows the resolver's selection pool to the
           chosen indices, in the order named. The generic append below left
           the whole pool intact (Q118 opponent pick of one of two cards then
           moved BOTH to hand). */
        if (pending_zone_code == RB_CORE_ZONE_SELECTED_CARDS) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, keep_sel, RB_MAX_ZONE);
            if (!keep_sel) return;
#else
            int keep_sel[RB_MAX_ZONE];
#endif
            int nk = 0;
            for (int i = 0; i < n_indices && nk < RB_MAX_ZONE; i++) {
                int index = indices ? indices[i] : -1;
                if (index >= 0 && index < g->n_selected_cards)
                    keep_sel[nk++] = g->selected_cards[index];
            }
            for (int i = 0; i < nk; i++) g->selected_cards[i] = keep_sel[i];
            g->n_selected_cards = nk;
            return;
        }
        /* No look pool: a PLAIN select over a real zone. Rust's
           handle_select_card appends the picked ids to selection.cards
           (choice/select_card.rs), and the next sequential step reads them as
           selected_cards / those_cards. The C answered nothing here, so the
           tail moved an EMPTY selection: measured Q118 H1 (opponent's pick
           never reached the final move) and bp4_004 (the two picked
           Nijigasaki members never reached the deck top). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
        if (!ids) return;
#else
        int ids[RB_MAX_ZONE];
#endif
        /* Same seat the producer scanned: the prompt's target_player_id when it
           names one (stamped by rb_effect_select_effect), else the owner. */
        int seat = owner;
        if (g->queue.pending.target_player_id && g->queue.pending.target_player_id[0]) {
            int t = rb_resolve_target_player(g, g->queue.pending.target_player_id);
            if (t >= 0) seat = t;
        }
        int is_stage_zone = rb_core_zone_is(rb_cstr(g->queue.pending.zone), RB_CORE_ZONE_STAGE);
        int zn = is_stage_zone ? RB_STAGE_SIZE
                               : rb_zone_cards(g, seat, rb_cstr(g->queue.pending.zone), ids, RB_MAX_ZONE);
        if (is_stage_zone) {
            for (int s = 0; s < RB_STAGE_SIZE; s++) ids[s] = g->p[seat].stage[s];
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[PLAIN_SEL] zone='%s' zn=%d n_idx=%d sel_before=%d ct='%s' allow_skip=%d\n",
                    rb_cstr(g->queue.pending.zone), zn, n_indices, g->n_selected_cards,
                    rb_cstr(g->queue.pending.card_type), g->queue.pending.allow_skip);
        for (int i = 0; i < n_indices; i++) {
            int index = indices ? indices[i] : -1;
            if (index < 0 || index >= zn) {
                RB_DEBUG_LOG("[PLAIN_SEL_SKIP_RANGE] i=%d index=%d zn=%d\n", i, index, zn);
                continue;
            }
            int cid = ids[index];
            if (cid < 0) continue;
            /* The prompt's own filter applies to the answer (Rust
               handle_select_card checks it): without this the waitroom card
               discarded by the COST was recorded as a live-card pick
               (measured Q214: the recovery leg then ran its pay gate on a
               non-live selection). */
            if (g->queue.pending.card_type && g->queue.pending.card_type[0] &&
                !rb_card_matches_type(cid, g->queue.pending.card_type)) {
                RB_DEBUG_LOG("[PLAIN_SEL_SKIP_TYPE] cid=%d ct='%s'\n",
                             cid, g->queue.pending.card_type);
                continue;
            }
            if (g->queue.pending.filter_group && g->queue.pending.filter_group[0] &&
                !rb_card_matches_group_str(cid, g->queue.pending.filter_group)) {
                RB_DEBUG_LOG("[PLAIN_SEL_SKIP_GROUP] cid=%d group='%s'\n",
                             cid, g->queue.pending.filter_group);
                continue;
            }
            RB_DEBUG_LOG("[PLAIN_SEL_PICK] cid=%d sel_now=%d\n",
                         cid, g->n_selected_cards);
            /* select_card.rs:146-147 (and :477, :555, :890): Rust NEVER
               records a duplicate --
                   if !self.selection.cards.contains(&cid) { push(cid); }
               Appending the opponent's pick of an already-selected card made
               [a,b,b], which the move's dedupe then folded back to [a,b]. */
            int dup = 0;
            for (int k = 0; k < g->n_selected_cards; k++)
                if (g->selected_cards[k] == cid) { dup = 1; break; }
            if (!dup && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = cid;
        }
        /* select_card.rs:1211-1215: a pick shorter than the prompt's count is
           re-offered for the remainder while candidates are left
           (`can_reprompt && max_count > taken && remaining > 0`). Without this
           the tail ran with a HALF selection: 果林's 「ウェイト状態の相手の数まで」
           select asked for 2, the answer gave 1, and the deck-top move placed
           one card where Rust places two. */
        int want = g->queue.pending.count;
        /* select_card.rs:1213-1215 keys the re-offer on `taken`, the TOTAL
           selection accumulated across answers (selection.cards.len()), not on
           this answer's picks: answering the last 2 of 3 when 1 was already
           taken must NOT re-prompt.

           AND it only re-offers when THIS answer picked something:
           stage_discard.rs's `may_reprompt` is
           `ctx.count > 0 && !mapped_indices.is_empty() && selected_so_far < ctx.count`.
           An EMPTY answer to a skippable prompt is the player finishing, so it
           must finalize with what it has. Without that half, 百生吟子's
           「…置いてもよい」 decline re-raised the same selection, and the SECOND
           answer's tail then ran because the そうした場合 gate had already been
           consumed by the first (measured D_ginko_decline: the opponent's
           member was rested after a decline). */
        if (want > 0 && g->n_selected_cards < want && n_indices > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, rem, RB_MAX_ZONE);
            if (!rem) return;
#else
            int rem[RB_MAX_ZONE];
#endif
            int n_rem = 0;
            for (int i = 0; i < zn && n_rem < RB_MAX_ZONE; i++) {
                int cid = ids[i];
                if (g->queue.pending.card_type && g->queue.pending.card_type[0] &&
                    !rb_card_matches_type(cid, g->queue.pending.card_type)) continue;
                if (g->queue.pending.filter_group && g->queue.pending.filter_group[0] &&
                    !rb_card_matches_group_str(cid, g->queue.pending.filter_group)) continue;
                int dup = 0;
                for (int k = 0; k < g->n_selected_cards; k++)
                    if (g->selected_cards[k] == cid) { dup = 1; break; }
                if (!dup) rem[n_rem++] = i;
            }
            if (n_rem > 0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_CHOICE_COPY(saved_heap, &g->queue.pending);
                if (!saved_heap) return;
#define saved (*saved_heap)
#else
                RbChoice saved __attribute__((cleanup(rb_choice_cleanup))) = {0};
                rb_choice_copy(&saved, &g->queue.pending);
#endif
                /* stage_discard.rs:579-580 `skippable = ctx.allow_skip ||
                   printed_max`: an 「N枚まで」 partial-pick re-prompt is an
                   OFFER and must stay skippable. */
                int rep_skip = saved.allow_skip || choice_discard_printed_max(g);
                rb_emit_choice(g, owner, RB_CHOICE_SELECT_CARD, saved.zone,
                               (saved.card_type && saved.card_type[0]) ? saved.card_type : NULL,
                               want - g->n_selected_cards, rep_skip, NULL);
                RbChoice *np = &g->queue.pending;
                rb_choice_set_description(np, saved.description);
                if (saved.filter_group && saved.filter_group[0])
                    rb_choice_set_str(&np->filter_group, saved.filter_group);
                np->cost_limit    = saved.cost_limit;
                np->cost_total    = saved.cost_total;
                if (saved.cost_limit_op && saved.cost_limit_op[0])
                    rb_choice_set_str(&np->cost_limit_op, saved.cost_limit_op);
                if (saved.cost_total_op && saved.cost_total_op[0])
                    rb_choice_set_str(&np->cost_total_op, saved.cost_total_op);
                if (saved.target_player_id && saved.target_player_id[0])
                    rb_choice_set_str(&np->target_player_id, saved.target_player_id);
                if (saved.target && saved.target[0])
                    rb_choice_set_str(&np->target, saved.target);
                rb_choice_set_route(np, RB_ROUTE_SELECT_CARDS);
                rb_i16vec_assign_int(&np->filtered_indices, rem, n_rem);
                /* This re-prompt block is the plain `select` action path. */
                np->is_select_action = 1;
                return;
#ifdef RB_PROFILE_TIGHT
#undef saved
#endif
            }
        }
        return;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, selected_flags, MAX_LOOKED);
    RB_TIGHT_HEAP_ARRAY(int, selected, MAX_LOOKED);
    if (!selected_flags || !selected) return;
#else
    int selected_flags[MAX_LOOKED] = {0};
    int selected[MAX_LOOKED];
#endif
    int n_selected = 0;
    /* A PLAIN `select` (not `look_and_select`) only RECORDS the pick: Rust's
       handle_select_card appends the chosen ids to selection.cards, and the
       destination/remainder placement below is the look_and_select Finalize.
       The C ran the finalize for both whenever a pool existed, so the four
       revealed cards were placed once here (selected -> destination, remainder
       -> discard) and AGAIN by the ability's own move-all over revealed_cards
       (parity_per_card e_kibiriver_multi_kasumi_select_one: waitroom 7 vs 4;
       the pool and revealed_cards are parallel copies of the same cards).
       The select effect is identified through the resume effect: the draw.c
       producer parks it as resume_eff but does NOT set g->look_tx.pending_select
       (that pointer is only for the look/look_and_select producers). */
    const AbilityEffect *plain_sel = g->look_tx.pending_select
                                         ? g->look_tx.pending_select
                                         : rb_resolver_resume_eff(g);
    (void)plain_sel;
    int prompt_is_look_pool = (pending_zone_code == RB_CORE_ZONE_LOOKED_AT);
    if (is_select && !prompt_is_look_pool) {
        for (int i = 0; i < n_indices; i++) {
            int index = indices ? indices[i] : -1;
            if (index < 0 || index >= pool->cards.n) continue;
            int cid = pool->cards.v[index];
            if (!look_card_allowed(g, cid)) continue;
            if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = cid;
        }
        rb_i16vec_clear(&pool->cards);
        look_end_offer(g);
        return;
    }
    for (int i = 0; i < n_indices && n_selected < MAX_LOOKED; i++) {
        int index = indices ? indices[i] : -1;
        if (index < 0 || index >= pool->cards.n || index >= MAX_LOOKED ||
            selected_flags[index]) continue;
        int cid = pool->cards.v[index];
        if (is_select && !look_card_allowed(g, cid)) continue;
        selected_flags[index] = 1;
        selected[n_selected++] = cid;
    }
    /* choice/select_card.rs:1177-1186 — reveal_selected_looked_at runs BEFORE
       handle_select_cards_looked_at validates per-group, so a rejected answer
       still leaves its picked cards in revealed_cards (and the ability
       terminates). */
    const AbilityEffect *reveal_sel = (is_select && g->look_tx.pool_select_offered)
                                          ? g->look_tx.pending_select
                                          : NULL;
    if (is_select && (g->queue.pending.is_reveal || rbe_reveal_bool(reveal_sel))) {
        for (int i = 0; i < n_selected; i++) {
            rb_revealed_push(g, selected[i], RB_REVEAL_ABILITY);
            rb_look_note_reveal_taken(g, selected[i]);
        }
    }
    if (is_select && g->look_tx.pool_select_offered && g->look_tx.pending_select) {
        int mpg = rbe_per_group_count_int(g->look_tx.pending_select);
        if (mpg > 0) {
            int prior = pool->taken;
            if (prior < 0) prior = 0;
            if (prior > g->n_selected_cards) prior = g->n_selected_cards;
            const int *hist = g->selected_cards + (g->n_selected_cards - prior);
            if (!look_per_group_ok(selected, n_selected, mpg, hist, prior)) {
                /* The whole answer is rejected and NOTHING moves: the pool and every
                   card stay where the look put them, and the ability terminates
                   (Rust's Err unwinds the resolution). */
                if (rb_ability_debug_enabled())
                    RB_DEBUG_LOG( "[LOOK_PER_GROUP_REJECT] mpg=%d n=%d\n", mpg, n_selected);
                g->look_tx.answer_rejected = 1;
                look_end_offer(g);
                return;
            }
        }
    }
    /* move/handlers.rs:1084 — the picks of EVERY answer join selection.moved_cards
       before a re-prompt returns. */
    if (is_select) {
        for (int i = 0; i < n_selected; i++) {
            if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = selected[i];
            if (g->recently_moved.n < RB_MAX_RECENTLY_MOVED)
                rb_i16vec_push(&g->recently_moved, selected[i]);
        }
    }
    /* choice/select_card.rs:1177-1183 -- a looked-at select whose select action
       carries `reveal` first REVEALS the picked cards before the per-group
       validation above (see the moved block near the selection). */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, remainder, MAX_LOOKED);
    if (!remainder) return;
#else
    int remainder[MAX_LOOKED];
#endif
    int n_remainder = 0;
    for (int i = 0; i < pool->cards.n && i < MAX_LOOKED && n_remainder < MAX_LOOKED; i++)
        if (!selected_flags[i]) remainder[n_remainder++] = pool->cards.v[i];
    if (!pool->from_deck) {
        for (int i = 0; i < n_selected; i++) look_remove_origin_card(player, pool->origin, selected[i]);
        for (int i = 0; i < n_remainder; i++) look_remove_origin_card(player, pool->origin, remainder[i]);
    }
    if (n_selected == 0 && discard_remaining < 0 &&
        (!remainder_destination || !*remainder_destination)) {
        if (rb_core_zone_is(pool->origin, RB_CORE_ZONE_DECK_BOTTOM)) {
            look_append_cards(&player->deck, remainder, n_remainder);
        } else if (rb_core_zone_is(pool->origin, RB_CORE_ZONE_DECK) || rb_core_zone_is(pool->origin, RB_CORE_ZONE_DECK_TOP)) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ordered, MAX_LOOKED);
            if (!ordered) return;
#else
            int ordered[MAX_LOOKED];
#endif
            for (int i = 0; i < n_remainder; i++) ordered[i] = remainder[n_remainder - 1 - i];
            look_prepend_cards(&player->deck, ordered, n_remainder);
        } else if (rb_core_zone_is(pool->origin, RB_CORE_ZONE_HAND)) {
            look_append_cards(&player->hand, remainder, n_remainder);
        } else if (rb_core_zone_is(pool->origin, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(pool->origin, RB_CORE_ZONE_WAITROOM)) {
            look_append_cards(&player->discard, remainder, n_remainder);
        } else {
            look_append_cards(&player->discard, remainder, n_remainder);
        }
rb_i16vec_clear(&pool->cards);
           look_end_offer(g);
           return;
    }
    /* move/mod.rs:3120-3157 -- the SECOND deck-order producer, and the only
     * consumer of `placement_order: any_order` in the `look_and_select` arm.
     *
     * The FIRST producer is move_missing.c:rb_move_maybe_prompt_deck_order (the
     * `move_cards` action), reachable from 15 of 985 abilities. This one is the
     * `look_and_select` effect's own Finalize step, so it fires when the player
     * picks >= 2 of the looked-at cards AND the select action declares
     * `placement_order: any_order` AND the destination is a deck. Measured over
     * cards/abilities.json: EXACTLY 11 look_and_select nodes in the whole corpus
     * carry placement_order=any_order, and all 11 ALSO carry any_number:true, so
     * the select's `max_select` is `total_available` (look.rs:867-877) rather
     * than the `count.unwrap_or(1)` default, and a player CAN hand back 2 or 3
     * indices. 10 of the 11 declare destination deck_top and 1 declares
     * deck_bottom, so `is_deck_dest` holds for all 11. (The `count: 1` trap that
     * killed one node in the FIRST batch does not bite here, and that was checked
     * rather than assumed.)
     *
     * The predicate is Rust's `needs_order` verbatim: is_deck_dest &&
     * placement_order == AnyOrder && selected_cards.len() > 1. `placement_order`
     * is read off the select action first and the parked `current` effect second,
     * which is mod.rs:3035-3046's `select_action.placement_order_any().or_else(
     * || current.and_then(|c| c.placement_order_any()))`.
     *
     * What the arm does, in Rust's order (mod.rs:3127-3157): the looked-at pool
     * BECOMES the selected cards, the REMAINDER goes to discard (or deck_bottom
     * when discard_remaining is false), and a `SelectTarget{target: "order",
     * allow_skip: false}` prompt opens. `rb_order_prompt_begin` is the shared
     * body of both producers (choice.c, reached through
     * rb_move_handle_order_selection -> choice.rs:2984-3055's
     * clear_choice_state_and_resume), and `reverse_pool` is 0 here because Rust's
     * second producer hands the cards over in the order chosen, not reversed.
     *
     * NOTE, PRE-EXISTING, NOT ADDRESSED HERE: Rust retains `selected_cards`
     * through `card_matches_cost_limit_op` (mod.rs:3107-3116) BEFORE computing
     * remaining_cards and needs_order. This C function has never applied a
     * select-action cost_limit to `selected[]` at all (see :719-726, which gate on
     * `look_card_allowed` only), so `n_selected` here can over-count relative to
     * Rust when a select action declares cost_limit. None of the 11 nodes
     * declares one (MEASURED), so it cannot change a verdict on this corpus, and
     * fixing it would reshape the whole function, which is out of scope here.
     */
    {
        static const RbLookWirePair s_look_placement_order_table[] = {
            { "any_order", 1 },
        };
        const AbilityEffect *ord_sel =
            (is_select && g->look_tx.pool_select_offered) ? g->look_tx.pending_select : NULL;
        const char *po = ord_sel ? rbe_placement_order_str(ord_sel) : NULL;
        if (!po && rb_resolver_resume_eff(g)) po = rbe_placement_order_str(rb_resolver_resume_eff(g));
        int is_deck_dest = destination &&
                           (rb_core_zone_is(destination, RB_CORE_ZONE_DECK_TOP) ||
                            rb_core_zone_is(destination, RB_CORE_ZONE_DECK) ||
                            rb_core_zone_is(destination, RB_CORE_ZONE_DECK_BOTTOM));
        if (is_deck_dest && po &&
            look_wire_lookup(po, s_look_placement_order_table, 1, 0) &&
            n_selected > 1) {
            /* mod.rs:3130-3137: the remainder goes to discard, or deck_bottom
             * when discard_remaining is false. `discard_remaining == -1` means the
             * key is absent, and Rust's `explicit_discard.unwrap_or(true)` makes
             * absent mean discard too, so the plain truthiness test is right. */
            for (int i = 0; i < n_remainder; i++) {
                if (discard_remaining)
                    look_append_cards(&player->discard, &remainder[i], 1);
                else
                    look_append_cards(&player->deck, &remainder[i], 1);
            }
look_end_offer(g);
           rb_order_prompt_set_to_bottom(g, rb_core_zone_is(destination, RB_CORE_ZONE_DECK_BOTTOM));
           rb_order_prompt_begin(g, owner, selected, n_selected, 0);
            return;
        }
    }

    /* Rule 5.4.1: 「置く」 moves each card into the named zone -- the
       destination and remainder dispatches below are that move. */
    const char *destination_zone = destination && *destination ? destination : "hand";
    if (rb_core_zone_is(destination_zone, RB_CORE_ZONE_DECK) || rb_core_zone_is(destination_zone, RB_CORE_ZONE_DECK_TOP)) {
        int deck_pos = rb_resolver_move_deck_pos(g);
        if (deck_pos > 0) {
            /* move/handlers.rs:1062-1070 — 「デッキの上からN番目に置く」 inserts
               at (n-1).min(deck.len()) in the order the cards were selected. */
            for (int i = 0; i < n_selected; i++) {
                int idx = deck_pos - 1;
                if (idx > player->deck.n) idx = player->deck.n;
                rb_bag_insert(&player->deck, idx, selected[i]);
            }
        } else {
            /* Rule 4.8.2: the main deck's order is managed, so putting cards back
               on top is order-sensitive (the reversal leaves ordered[0] topmost). */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ordered, MAX_LOOKED);
            if (!ordered) return;
#else
            int ordered[MAX_LOOKED];
#endif
            for (int i = 0; i < n_selected; i++) ordered[i] = selected[n_selected - 1 - i];
            look_prepend_cards(&player->deck, ordered, n_selected);
        }
    } else if (rb_core_zone_is(destination_zone, RB_CORE_ZONE_DECK_BOTTOM)) {
        look_append_cards(&player->deck, selected, n_selected);
    } else if (rb_core_zone_is(destination_zone, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(destination_zone, RB_CORE_ZONE_WAITROOM)) {
        look_append_cards(&player->discard, selected, n_selected);
    } else if (rb_core_zone_is(destination_zone, RB_CORE_ZONE_STAGE)) {
        look_place_stage(g, player, selected, n_selected);
    } else if (rb_core_zone_is(destination_zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        /* Rust puts a revealed pick UNDER the host member (the select action's
           destination under_member; the host is the activating card carried by
           resume_host). The C had no arm, so LL-bp8-001-R＋'s
           「メンバーカードを1枚公開し、このメンバーの下に置いてもよい」 put the
           card into the HAND instead of under the joint card. */
        int host2 = rb_resolver_resume_host(g);
        int slot = -1;
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (player->stage[s] == host2) { slot = s; break; }
        if (slot >= 0) {
            for (int i = 0; i < n_selected; i++)
                rb_stage_place_under_card(player, slot, selected[i]);
        } else {
            for (int i = 0; i < n_selected; i++)
                rb_place_card_in_zone(g, owner, selected[i], "under_member", -1);
        }
    } else {
        look_append_cards(&player->hand, selected, n_selected);
    }
    /* move/handlers.rs:1084 — update resolver's Selection.moved_cards with the
       cards moved by this look_and_select so a following conditional_on_result
       inspects these cards instead of earlier hand-cost cards. */
    if (n_selected > 0)
        rb_resolver_moved_assign(g, selected, n_selected);
    /* Do NOT purge revealed_cards here. Rust's handle_select_cards_looked_at
       (move/handlers.rs:1048-1056) takes the picked cards from looked_at_cards
       and places them with place_card_in_zone_checked (NOT the batch move_cards
       or atomic_take_for_transfer), which deliberately leaves revealed_cards
       intact so a following cost_from_revealed step
       (change_state.rs:505-512) still reads gs.revealed_cards.first(). Purging
       here regressed tp_joint_card_live_start's
       test_bp4_debut_wait_opponent_members_after_selection (all opponent
       members waited instead of only cost<=2). The stale-snapshot purge that
       fixes revealed-source duplication belongs on physical-transfer
       primitives (Rust's purge_revealed_snapshot, abilities/mod.rs:763), not
       on the looked-at selection finalize. */
    /* Q86/Q122 (move/handlers.rs:785-803): refresh timing of this finalize.
       Taking cards out of the deck-sourced pool can empty the main deck -- the
       refresh then fires at the next check timing, not here. A rearrangement
       back onto the deck never refreshes at all, because for refresh purposes
       the looked-at cards never left the deck zone. */
const char *remainder_zone = remainder_destination && *remainder_destination
                                     ? remainder_destination
                                     : (discard_remaining != 0 ? "discard" : "deck_top");
    const AbilityEffect *sel = (is_select && g->look_tx.pool_select_offered) ? g->look_tx.pending_select : NULL;
    /* move/mod.rs:3205-3230 — a select whose count is not satisfied yet
       RE-PRESENTS the leftover pool instead of flushing it. The chosen cards are
       already at their destination; only the unchosen looked-at cards survive and
       the next prompt offers min(max - taken, remaining). Without this the
       ability ended after a single pick, so 「最大3枚」 could never take 3. */
    /* move/handlers.rs:971 `cumulative_taken = carried.looked_at_taken` -- the
       running total across answers of this look window, NOT this answer's
       picks. Using n_selected here re-offered a prompt after the 3rd pick of a
       「3枚まで」 (parity_look_and_filter d_you_select_3). */
    /* move/handlers.rs:970-971 -- looked_at_taken is INCREMENTED by this
       answer's picks BEFORE the re-prompt arithmetic reads it, so the running
       total includes them. The old code used this answer's n_selected alone
       and re-offered after the last allowed pick (parity_look_and_filter
       d_you_select_3, i_honoka_score_2). */
    int cumulative = pool->taken + n_selected;
    if (is_select && n_selected > 0 && n_remainder > 0 &&
        look_select_wants_more(g, sel, cumulative, n_remainder)) {
        /* handlers.rs:1113-1127 gates the re-prompt on the ELIGIBLE
           remainder (remaining_indices), not on every leftover card: a
           zero-option prompt is worse than none (the remainder is then
           stranded instead of milled). The old code re-offered whenever any
           remainder existed, so after taking the only eligible card it asked
           again and the next blind pick took a filtered-out one
           (parity_look_and_filter a_kanata_takes_eligible). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, filtered, MAX_LOOKED);
        if (!filtered) return;
#else
        int filtered[MAX_LOOKED];
#endif
        int n_filtered = 0;
        int mpg2 = sel ? rbe_per_group_count_int(sel) : 0;
        int sel_start = g->n_selected_cards - cumulative;
        if (sel_start < 0) sel_start = 0;
        for (int i = 0; i < n_remainder && n_filtered < MAX_LOOKED; i++) {
            if (!look_select_matches(g, sel, remainder[i])) continue;
            /* handlers.rs:1134-1160 — per-group cap excludes series already taken
               up to max_per_group (earlier answers + this answer). */
            if (mpg2 > 0) {
                const char *series = look_card_series_name(remainder[i]);
                if (series &&
                    look_series_count(series, g->selected_cards + sel_start,
                                      g->n_selected_cards - sel_start) >= mpg2)
                    continue;
            }
            filtered[n_filtered++] = i;
        }
        /* handlers.rs:1167-1168 remaining_selections =
           (max_select - cumulative_taken).min(remaining_indices.len()) */
        int offer = look_select_max_count(sel, cumulative, n_remainder) - cumulative;
        if (offer > n_filtered) offer = n_filtered;
        if (n_filtered > 0 && offer > 0) {
            pool->taken = cumulative;
            rb_i16vec_clear(&pool->cards);
            for (int i = 0; i < n_remainder; i++) look_append(pool, remainder[i]);
            look_emit_pool_choice(g, owner, sel, filtered, n_filtered, offer, 1);
            g->queue.pending.after_look = (AbilityEffect *)g->look_tx.reprompt_followup;
            return;
        }
    }
    if (is_select) pool->taken = cumulative;
    if (rb_core_zone_is(remainder_zone, RB_CORE_ZONE_LOOKED_AT)) {
        rb_i16vec_clear(&pool->cards);
        for (int i = 0; i < n_remainder; i++) look_append(pool, remainder[i]);
        return;
    }
    if (rb_core_zone_is(remainder_zone, RB_CORE_ZONE_DECK) || rb_core_zone_is(remainder_zone, RB_CORE_ZONE_DECK_TOP)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ordered, MAX_LOOKED);
        if (!ordered) return;
#else
        int ordered[MAX_LOOKED];
#endif
        for (int i = 0; i < n_remainder; i++) ordered[i] = remainder[n_remainder - 1 - i];
        look_prepend_cards(&player->deck, ordered, n_remainder);
    } else if (rb_core_zone_is(remainder_zone, RB_CORE_ZONE_DECK_BOTTOM)) {
        look_append_cards(&player->deck, remainder, n_remainder);
    } else if (rb_core_zone_is(remainder_zone, RB_CORE_ZONE_HAND)) {
        look_append_cards(&player->hand, remainder, n_remainder);
    } else if (rb_core_zone_is(remainder_zone, RB_CORE_ZONE_STAGE)) {
        look_place_stage(g, player, remainder, n_remainder);
    } else {
        look_append_cards(&player->discard, remainder, n_remainder);
    }
    /* move/handlers.rs:1245-1252 — when the remainder is discarded the looked-at
       cards are FINALIZED as a movement batch (`finalize_card_movement(gs,
       &remaining_cards, &dest_zone, "deck_top", ...)`): typed movement events
       (batch + turn log) with source "deck_top", not just a bare
       recently_moved push. Without them a source+destination watcher
       (「このメンバーがステージから控え室に置かれたとき」 大沢瑠璃乃
       PL!HS-bp5-003-R＋) matched a deck→waitroom look move, because the only
       zone evidence left was "the card now sits in the waitroom". */
    int finalize_remainder = discard_remaining != 0;
    for (int i = 0; i < n_remainder; i++) {
        if (finalize_remainder)
            rb_record_card_movement(g, remainder[i], RB_CORE_ZONE_DECK_TOP,
                                    rb_core_zone_from_source_str(remainder_zone), owner, 1);
        else if (g->recently_moved.n < RB_MAX_RECENTLY_MOVED)
            rb_i16vec_push(&g->recently_moved, remainder[i]);
    }
rb_i16vec_clear(&pool->cards);
   look_end_offer(g);
}

void rb_look_resume(GameState *g, int actor, int selected_idx, const char *destination, int is_select)
{    int lo = g->queue.pending.look_owner;
    int owner = g && lo >= 0 && lo < 2
                    ? lo
                    : (actor >= 0 && actor < 2 ? actor : 0);
    int discard_remaining = -1;
    const char *remainder = NULL;
    if (g && rb_resolver_resume_eff(g)) {
        if (rbe_discard_remaining_has(rb_resolver_resume_eff(g)))
            discard_remaining = rbe_discard_remaining_int(rb_resolver_resume_eff(g)) != 0;
        remainder = rbe_remainder_destination_str(rb_resolver_resume_eff(g));
    }
    int index = selected_idx;
    rb_look_resume_indices(g, owner, &index, selected_idx < 0 ? 0 : 1,
                           destination, remainder, discard_remaining, is_select);
}

/* The MOVER's own take prompt (produced by move.c's rb_move_prompt_card_
   selection over revealed_cards). Rust's handle_select_card only STORES the
   picks; the mover then takes exactly those from the pool and places them. The
   generic look finalize is wrong for it on a DECK-origin pool:
   look_remove_origin_card is skipped when pool->from_deck, so the taken card
   stayed in revealed_cards AND was copied to the destination, while the
   untouched remainder was flushed to the waitroom (parity_score_per_card2 Q253
   case 2: Kanan moved the only revealed live and GALAXY still counted it, +1
   instead of +0). Called from choice.c's mode-2 dispatch when the saved effect
   is a move_cards; indices are already mapped to pool positions. */
void rb_look_resume_move_answer(GameState *g, int owner, const int *indices, int n_indices)
{
    if (!g || owner < 0 || owner > 1) return;
    LookPool *pool = &g->look_tx.pool[owner];
    /* Rule 5.4.1: each picked card is moved into the destination zone once --
       the revealed copy is removed first so the card cannot exist twice. */
    const char *dst = rb_resolver_move_destination(g)[0]
                          ? rb_resolver_move_destination(g) : "waitroom";
    for (int i = 0; i < n_indices; i++) {
        int index = indices ? indices[i] : -1;
        if (index < 0 || index >= pool->cards.n) continue;
        int cid = pool->cards.v[index];
        rb_revealed_remove(g, cid);
        rb_place_card_in_zone(g, owner, cid, dst, -1);
        if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
    rb_i16vec_clear(&pool->cards);
    look_end_offer(g);
}

/* Reveal cards from the target's deck top into the looked_at pool until
   `pred` returns true (or the deck empties). Mirrors engine/src/ability/look.rs
   reveal_until — the matched card and everything revealed above it become the
   looked_at pool (gs.looked_at_cards = all_revealed). */
/* Rule 4.8.2: the main deck is a non-public zone with managed order, so the
   walk is defined from the top and each shown card is recorded as revealed. */
static int reveal_until(GameState *g, int who, int (*pred)(const GameState*, int cid))
{
    RbPlayer *player = &g->p[who];
    LookPool *pool = &g->look_tx.pool[who];
    look_pool_reset(pool, who, "deck_top");
    pool->from_deck = 1;
    int refreshed = 0;
    for (;;) {   /* terminates when deck + one refresh are exhausted */
        if (player->deck.n == 0) {
            if (refreshed || player->discard.n == 0) break;
            /* Rule 10.2.2.1: the main deck is empty and the waitroom is not,
               so the refresh runs mid-instruction (Rule 10.2.1 allows it). */
            rb_player_refresh(g, who);
            refreshed = 1;
            if (player->deck.n == 0) break;
        }
        int cid = look_take_top(&player->deck);
        look_append(pool, cid);
        look_record_revealed(g, who, &cid, 1);
        if (pred(g, cid)) return 1;
    }
    return 0;
}

static int card_is_live_pred(const GameState *g, int cid){
    (void)g;
    Card c; if(!rb_decode_card_by_index((uint32_t)cid,&c)) return 0;
    int r = (c.type_flags & 0x3) == 1; rb_free_card(&c); return r;
}

/* Adapter so card_matches_card_type_filter (int,int) can be used as a
   reveal_until predicate (const GameState*,int). */
/* R3e-3: reveal predicates read GameState.look_tx.reveal_ctype/cost_limit/op. */
static int card_type_pred(const GameState *g, int cid){
    (void)g;
    return card_matches_card_type_filter(cid, g->look_tx.reveal_ctype);
}

/* Mirror look.rs::execute_reveal_until_target — reveal from the deck until a card
    matching card_type (and, for member_card, cost_limit op) is found. The predicate
    layers the optional cost gate on top of the card_type gate. */
static int card_type_cost_pred(const GameState *g, int cid){
    (void)g;
    if (!g->look_tx.reveal_ctype) return 0;
    if (!card_matches_card_type_filter(cid, g->look_tx.reveal_ctype)) return 0;
    /* cost_limit only applies when the selected card_type is member_card. */
    if (g->look_tx.reveal_cost_limit >= 0 && rb_effect_card_type_is(g->look_tx.reveal_ctype, RB_ECT_MEMBER_CARD))
        if (!rb_card_matches_cost_limit(cid, g->look_tx.reveal_cost_limit, g->look_tx.reveal_cost_op)) return 0;
    return 1;
}

void rb_effect_reveal_until_live_card(GameState *g, int actor, AbilityEffect *e)
{
    int who = look_target_player(g, actor, e);
    reveal_until(g, who, card_is_live_pred);
}

void rb_effect_reveal_until_chosen_card(GameState *g, int actor, AbilityEffect *e)
{
    int who = look_target_player(g, actor, e);
    /* vm.c:1098-1112 — `card_type` is stored in the STRUCT FIELD and the branch
       `continue`s, so it is NEVER in the extras table (MEASURED 0 of 1221
       effect nodes across 1074 abilities carry it as an extra). A bare
       rb_effect_extra(e,"card_type") is therefore permanently NULL. Rust reads the
       typed `effect.card_type_any()`; the field-first-with-fallback idiom is the
       shape draw.c:444 and look.c:976 already use. */
    const char *card_type = look_filter_card_type(e);
    g->look_tx.reveal_ctype = card_type ? card_type : "live_card";
    reveal_until(g, who, card_type ? card_type_pred : card_is_live_pred);
}

/* Mirror look.rs::execute_reveal_until_target — reveal from the deck until a card
    matching card_type (and the member_card cost_limit gate) is found. On a match
    the matched card is moved to the FRONT of the looked_at pool; on no match the
    pool is cleared, mirroring Rust's matched_idx reordering. */
void rb_effect_reveal_until_target(GameState *g, int actor, AbilityEffect *e)
{
    int who = look_target_player(g, actor, e);
    /* Same defect as rb_effect_reveal_until_chosen_card above: `card_type` lives
       in the struct field, never in the extras table. */
    const char *card_type = look_filter_card_type(e);
    if (!card_type && g->look_tx.or_answer[0]) card_type = g->look_tx.or_answer;
    if (rb_ability_debug_enabled())
        RB_DEBUG_LOG( "[REVEAL_UNTIL] own_type='%s' answer='%s' effective='%s'\n",
                look_filter_card_type(e) ? look_filter_card_type(e) : "-",
                g->look_tx.or_answer[0] ? g->look_tx.or_answer : "-",
                card_type ? card_type : "-");
    const char *cost_operator = rbe_cost_limit_operator_str(e);
    g->look_tx.reveal_ctype = card_type ? card_type : "live_card";
    g->look_tx.reveal_cost_limit = rbe_cost_limit_has(e) ? rbe_cost_limit_int(e) : -1;
    g->look_tx.reveal_cost_op = cost_operator;
    LookPool *pool = &g->look_tx.pool[who];
    int matched = reveal_until(g, who, card_type_cost_pred);
    if (matched && pool->cards.n > 1) {
        int matched_card = pool->cards.v[pool->cards.n - 1];
        for (int i = pool->cards.n - 1; i > 0; i--) pool->cards.v[i] = pool->cards.v[i - 1];
        pool->cards.v[0] = matched_card;
    } else if (!matched) {
        rb_i16vec_clear(&pool->cards);
    }
}

/* -- execute_reveal_per_group -- */
void rb_effect_reveal_per_group(GameState *g, int actor, AbilityEffect *e) {
    int who = look_target_player(g, actor, e);
    int count = rb_effect_count(g, who, -1, e, g->last_draw_count);
    if (count < 0) count = 0;
    RbPlayer *player = &g->p[who];
    const char *source = rb_effect_source_str(e) && *rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand";
    int card_ids[RB_MAX_ZONE];
    int n_cards = 0;
    if (rb_core_zone_is(source, RB_CORE_ZONE_HAND)) {
        for (int i = 0; i < player->hand.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = player->hand.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP)) {
        int take = count < player->deck.n ? count : player->deck.n;
        for (int i = 0; i < take && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = player->deck.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(source, RB_CORE_ZONE_WAITROOM)) {
        for (int i = 0; i < player->discard.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = player->discard.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT)) {
        LookPool *pool = &g->look_tx.pool[who];
        for (int i = 0; i < pool->cards.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = pool->cards.v[i];
    }
    look_record_revealed(g, who, card_ids, n_cards);
}

/* -- execute_reveal -- */
void rb_effect_reveal(GameState *g, int actor, AbilityEffect *e) {
    int who = look_target_player(g, actor, e);
    if (rb_ability_debug_enabled())
        RB_DEBUG_LOG( "[REVEAL] src=%s count=%d multi=%d ct='%s' answer='%s' actor=%d who=%d\n",
                (rb_effect_source_str(e) && *rb_effect_source_str(e)) ? rb_effect_source_str(e) : "hand",
                e->count, rbe_multiple_targets_bool(e),
                e->card_type_field[0] ? e->card_type_field : "-",
                g->look_tx.or_answer[0] ? g->look_tx.or_answer : "-", actor, who);
    int count = rb_effect_count(g, who, -1, e, g->last_draw_count);
    if (count < 0) count = 0;
    RbPlayer *player = &g->p[who];
    const char *source = rb_effect_source_str(e) && *rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand";
    const char *card_type = e->card_type_field[0] ? e->card_type_field
                                                  : rbe_card_type_str(e);
    if (!card_type && g->look_tx.or_answer[0]) card_type = g->look_tx.or_answer;
    int any_number = rbe_any_number_bool(e);
    int is_max = rbe_max_bool(e);
    int blind = rbe_blind_bool(e);
    int is_optional = e->is_optional ? 1 : 0;
    int available = 0;
    if (rb_core_zone_is(source, RB_CORE_ZONE_HAND)) available = player->hand.n;
    else if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT)) available = g->look_tx.pool[who].cards.n;
    else if (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP)) available = player->deck.n;
    /* cost/handlers.rs:1988-2010 pay_cost_reveal: a reveal COST with no
       explicit count is "any number" and ALWAYS opens the SelectCard
       (has_explicit_count is false, so the auto-reveal branch is skipped even
       when the hand holds exactly one card). The C decoded the absent count as
       -1 and rb_effect_count answers 1, so count < available was false for a
       one-card hand and the reveal ran silently (parity_abilitymod_conditional
       A1: no prompt from the one-card hand, then the cost total read 0). The
       same inline-activation detection as move.c's hand-cost prompt is used
       because a plain reveal cost is run as an ordinary effect. */
    AbilityEffect *act = rb_resolver_activation_act(g);
    int in_cost = rb_in_cost_payment(g) ||
                  (act && act->n_child >= 2 && act->child[0] == e);
    int any_cost_reveal = in_cost && e->count < 0;
    if ((rb_core_zone_is(source, RB_CORE_ZONE_HAND) || rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT)) && available > 0 &&
        (is_max || is_optional || count == 0 || count < available || any_cost_reveal)) {
        /* look.rs::offer_reveal_choice (look.rs:222-277) */
        /* Rule 4.11.2: the hand is a non-public zone that only its owner may
           inspect freely, so a hand reveal is the instruction that makes the
           chosen cards visible to the other player. */
        /* cost/handlers.rs:1988-2039 pay_cost_reveal: a reveal COST without an
           explicit count opens `Choice::select_cards(source, 0, ..., true)` —
           count 0 with allow_skip (any number), never count 1. On the inline
           activation path this leaf is executed as an ordinary effect by
           engine.c:610 (only sequential_cost / choice_condition / change_state
           are routed through rb_pay_cost), so rb_effect_count's default of 1
           was emitted as `PD SelectCard:1` where Rust expects `:0`, and the
           answer path then rejected any-number selections. Mirror Rust's
           explicit-count predicate here for that cost leaf. */
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, source, card_type,
                       any_number ? available : (any_cost_reveal ? 0 : count),
                       any_number || is_optional || is_max || any_cost_reveal, NULL);
    g->queue.pending.look_owner = who;
    rb_queue_pause_for_choice(g, &g->queue.pending);
        g->queue.pending.is_reveal = 1;
        g->queue.pending.blind = blind;
        { char tpidbuf[16]; snprintf(tpidbuf, sizeof tpidbuf, "p%d", who + 1);
          rb_choice_set_str(&g->queue.pending.target_player_id, tpidbuf); }
        /* Rust routes the ANSWER seat on Choice.picker FIRST
           (core/game_state/abilities/mod.rs:369-390): "opponent" -> the other
           seat, otherwise the entry owner. The pause above stamped from the
           ZONE owner (target_player_id), which is inverted for both reveal
           shapes -- Q176 reveals YOUR hand and the OPPONENT picks, PR-014
           reveals the OPPONENT's and YOU pick -- so re-stamp here, the same
           pattern misc.c's choice_maker uses. */
        {
            const char *picker = rbe_picker_str(e);
            if (picker && *picker) {
                /* `actor` is the ability owner, so the picker's SEAT is decided
                   the way mod.rs:378-383 decides it: opponent -> the other seat,
                   anything else -> the owner. Stored as a seat token because the
                   C getter (rb_get_pending_choice_player_id) reads seat ids. */
                int seat = rb_target_player_is(picker, RB_TARGET_OPPONENT) ? (actor ^ 1) : actor;
                { char pkbuf[16]; snprintf(pkbuf, sizeof pkbuf, "p%d", seat + 1);
                  rb_choice_set_str(&g->queue.pending.picker, pkbuf); }
                if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    snprintf(g->queue.entries[g->queue.cur].choice_player_id,
                             sizeof(g->queue.entries[g->queue.cur].choice_player_id),
                             "p%d", seat + 1);
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    RB_DEBUG_LOG( "[PICKER] actor=%d picker=%s seat=p%d cur=%d n=%d\n",
                            actor, picker, seat + 1, g->queue.cur, g->queue.n_entries);
            }
        }
        if (rbe_cost_limit_has(e)) {
            g->queue.pending.cost_limit = rbe_cost_limit_int(e);
            const char *op = rbe_cost_limit_operator_str(e);
            if (!op) op = rbe_operation_str(e);
            if (op) rb_choice_set_str(&g->queue.pending.cost_limit_op, op);
        }
        const char *group = rbe_group_names_str(e);
        if (group) rb_choice_set_str(&g->queue.pending.filter_group, group);
        const char *characters = rbe_characters_str(e);
        if (characters) {
            const char *names[8];
            char buffer[256];
            int nch = look_split_list(characters, names, 8, buffer, sizeof(buffer));
            rb_strvec_clear(&g->queue.pending.characters);
            for (int i = 0; i < nch; i++)
                rb_strvec_push_dup(&g->queue.pending.characters, names[i]);
        }
        rb_resolver_set_resume_eff(g, e);
        g->queue.pending.is_select_action = 0;
        
        if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, actor);
        return;
    }
    int card_ids[RB_MAX_ZONE];
    int n_cards = 0;
    int reveal_multi = rbe_multiple_targets_bool(e);
    int multi_deck_revealed = 0;
    if (rb_core_zone_is(source, RB_CORE_ZONE_HAND)) {
        for (int i = 0; i < player->hand.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = player->hand.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP)) {
        /* Peek only — the cards stay on the deck for the conditional
           move_cards to consume (look.rs:356-362).
           Rule 4.8.2: the main deck is a non-public zone, so showing its top
           cards does not move them.
           multiple_targets: look.rs reveals ONE card at a time until the
           chosen type/cost filter matches; the matched card leads the pool so
           the following move_cards(looked_at -> hand, count 1) takes it and
           looked_at_remaining -> discard takes the rest. The C had no loop at
           all, so PL!-pb1-001-R never stopped and the target never reached
           hand (the deck was drained into the pool). */
        int multi = reveal_multi;
        if (multi) {
            int cl = -1;
            const char *clop = NULL;
            if (rbe_cost_limit_has(e)) { cl = rbe_cost_limit_int(e); clop = rbe_cost_limit_operator_str(e); }
            int scanned[RB_MAX_ZONE]; int ns = 0;
            int match_idx = -1;
            int refreshed = 0;
            /* look.rs::reveal_until — draw ONE card at a time from the deck
               top; when the deck empties and the waitroom is not empty, the
               ONE refresh runs mid-instruction (Rule 10.2.2.1) and the walk
               continues with the refreshed deck (q166 no_member_in_deck_refresh
               and q167 deck_exhausted_during_reveal). The old scan only walked
               the pre-refresh deck and left the discarded cost card (a member)
               unrevealed. */
            while (ns < RB_MAX_ZONE) {
                if (player->deck.n == 0) {
                    if (refreshed || player->discard.n == 0) break;
                    rb_player_refresh(g, who);
                    refreshed = 1;
                    if (player->deck.n == 0) break;
                }
                int cid = look_take_top(&player->deck);
                scanned[ns] = cid;
                int ok = (!card_type || card_matches_card_type_filter(cid, card_type));
                if (rb_ability_debug_enabled())
                    RB_DEBUG_LOG( "[REVEAL_SCAN] i=%d cid=%d type='%s' ok=%d cl=%d clop='%s'\n",
                            ns, cid, card_type ? card_type : "-", ok, cl, clop ? clop : "-");
                /* look.rs:1653-1656 -- cost_limit only applies when the
                   selected card_type is member_card (ability text: "live_card
                   or member_card with cost >= 10"). Applying it to the live
                   branch rejected PL!-sd1-019-SD (cost 0) on a live search. */
                if (ok && cl >= 0 && card_type && rb_effect_card_type_is(card_type, RB_ECT_MEMBER_CARD)) {
                    ok = rb_card_matches_cost_limit(cid, cl, clop);
                    if (rb_ability_debug_enabled())
                        RB_DEBUG_LOG( "[REVEAL_COST] cid=%d cl=%d clop='%s' ok=%d\n",
                                cid, cl, clop ? clop : "-", ok);
                }
                ns++;
                if (ok) { match_idx = ns - 1; break; }
            }
            /* Rust look.rs::reveal_until_check pushes every drawn card into
               gs.revealed_cards IN DRAW ORDER (one per iteration); only
               gs.looked_at_cards is reordered (execute_reveal_until_target:
               matched first, then the rest). */
            n_cards = 0;
            for (int i = 0; i < ns; i++)
                look_record_revealed(g, who, &scanned[i], 1);
            multi_deck_revealed = 1;
            if (match_idx >= 0) {
                /* A match was found: the match enters the looked_at pool FIRST
                   and the skipped reveals follow it, so the remainder step still
                   drains them (live_skips_members asserts that). */
                card_ids[n_cards++] = scanned[match_idx];
                for (int i = 0; i < ns; i++)
                    if (i != match_idx && n_cards < RB_MAX_ZONE)
                        card_ids[n_cards++] = scanned[i];
            }
            /* look_take_top already removed each drawn card from the deck (and
               a refresh replaced the deck contents), so nothing is shifted. */
        } else {
            /* look.rs:449-456 -- the PLAIN reveal is PEEK ONLY: "don't drain
               from deck here. The card stays in the deck until the conditional
               move_cards consumes it." Only the multiple_targets reveal-until
               above drains (its looked_at pool owns the cards). Draining here
               regressed parity_executor_dispatch's "reveal does not drain the
               deck (got 1 expected 3)". */
            int take = count < player->deck.n ? count : player->deck.n;
            for (int i = 0; i < take && n_cards < RB_MAX_ZONE; i++)
                card_ids[n_cards++] = player->deck.v[i];
        }
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT)) {
        /* look.rs:364-370 — the looked_at arm runs the type/heart filter. */
        LookPool *pool = &g->look_tx.pool[who];
        for (int i = 0; i < pool->cards.n && n_cards < RB_MAX_ZONE; i++)
            if (look_reveal_candidate_ok(e, pool->cards.v[i], card_type))
                card_ids[n_cards++] = pool->cards.v[i];
    }
    /* look.rs:375-379 — `blind` only decorates the prompt; the revealed pool
       is recorded either way. */
    /* Rule 9.6.3.1.4: for a card in a non-public zone, the information needed
       to select it is not guaranteed -- a blind pick is the prompt shape for
       exactly that. */
    if (!reveal_multi &&
        (rb_core_zone_is(source, RB_CORE_ZONE_DECK) ||
         rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP) ||
         rb_core_zone_is(source, RB_CORE_ZONE_DECK_BOTTOM))) {
        rb_revealed_prune_stale_ability(
            g, rb_gsc_current_ability_source_card_id(g));
    }
    if (!multi_deck_revealed)
        look_record_revealed(g, who, card_ids, n_cards);
    /* Only the multiple_targets reveal-until (look.rs execute_reveal_until_*)
       OWNS the revealed cards in gs.looked_at_cards, so only that shape fills
       the C looked pool. A PLAIN deck_top reveal is a PEEK (Rust
       look.rs:449-456): the cards stay in the deck and live only in
       gs.revealed_cards, which is what a following source="revealed_cards"
       select/move reads. Filling g_look for every deck reveal was the lazy
       shortcut that misrouted select_cards source=revealed_cards through the
       looked_at finalize (soak seed 1353449473 decks=1/0 first=0 step=626,
       card 3011 duplicated into hand+deck). The pool is still marked
       from_deck=0/origin="deck_top" because the reveal-until drained those
       cards out of the deck itself. */
    if (reveal_multi && (rb_core_zone_is(source, RB_CORE_ZONE_DECK) || rb_core_zone_is(source, RB_CORE_ZONE_DECK_TOP))) {
        LookPool *lp = &g->look_tx.pool[who];
        rb_i16vec_clear(&lp->cards);
        lp->from_deck = 0;
        lp->owner = who;
        snprintf(lp->origin, sizeof lp->origin, "deck_top");
        for (int i = 0; i < n_cards; i++)
            look_append(lp, card_ids[i]);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[POOL_APPEND] who=%d n_cards=%d lp_n=%d\n",
                    who, n_cards, lp->cards.n);
    }
}

/* -- execute_select -- */
void rb_effect_select(GameState *g, int actor, AbilityEffect *e) {
    int who = actor;
    if (rb_target_player_is(e->target, RB_TARGET_OPPONENT)) who = actor ^ 1;
    RbPlayer *P = &g->p[who];
    /* look.rs::handle_or_card_types -- the "choose live_card or member_card"
       gate of PL!-pb1-001-R. The C fields (g->look_tx.or_gate_issued /
       g->look_tx.or_answer) were declared but never written or read, so the type
       choice was never offered and the reveal always hunted "live_card". */
    if (!g->look_tx.or_answer[0]) {
        const char *types[8]; char tbuf[128];
        int nt = look_or_card_types(e, types, 8, tbuf, sizeof tbuf);
        if (rb_ability_debug_enabled())
            RB_DEBUG_LOG( "[OR_GATE] action=%s nt=%d raw='%s'\n",
                    rb_effect_action_str(e) ? rb_effect_action_str(e) : "-", nt,
                    rbe_or_card_types_str(e) ? rbe_or_card_types_str(e) : "-");
        if (nt > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_CHOICE_VAR(ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
#endif
            ch.kind = RB_CHOICE_SELECT_TARGET;
            rb_choice_set_str(&ch.target, "or_card_types");
            ch.count = 1;
            for (int i = 0; i < nt && i < 8; i++)
                rb_strvec_push_dup(&ch.heart_options, types[i]);
            ch.actor = actor;
            rb_choice_set_description(&ch, "Choose a card type");
            rb_queue_pause_for_choice(g, &ch);
            rb_resolver_set_resume_eff(g, e);
            g->look_tx.or_gate_issued = 1;
            return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    }
    const char *source = rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand";
    const char *card_type = e->card_type_field[0] ? e->card_type_field
                                                  : rbe_card_type_str(e);
    if (!card_type && g->look_tx.or_answer[0]) card_type = g->look_tx.or_answer;
    int count = e->count >= 0 ? e->count : 1;
    int is_optional = e->is_optional ? 1 : 0;
    int card_ids[RB_MAX_ZONE];
    int n_cards = 0;
    if (rb_core_zone_is(source, RB_CORE_ZONE_HAND)) {
        for (int i = 0; i < P->hand.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = P->hand.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DECK)) {
        int take = count < P->deck.n ? count : P->deck.n;
        for (int i = 0; i < take && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = P->deck.v[P->deck.n - 1 - i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_DISCARD) || rb_core_zone_is(source, RB_CORE_ZONE_WAITROOM)) {
        for (int i = 0; i < P->discard.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = P->discard.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_STAGE)) {
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT && n_cards < RB_MAX_ZONE)
                card_ids[n_cards++] = P->stage[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_LOOKED_AT)) {
        LookPool *lp = &g->look_tx.pool[who];
        for (int i = 0; i < lp->cards.n && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = lp->cards.v[i];
    } else if (rb_core_zone_is(source, RB_CORE_ZONE_SELECTED_CARDS)) {
        for (int i = 0; i < g->n_selected_cards && n_cards < RB_MAX_ZONE; i++)
            card_ids[n_cards++] = g->selected_cards[i];
    }
    /* look.rs:609-636 — the candidate list is narrowed by the card-type and
       heart-colour filter before it becomes the looked-at pool. */
    int filtered[RB_MAX_ZONE];
    int n_filtered = 0;
    for (int i = 0; i < n_cards; i++)
        if (look_reveal_candidate_ok(e, card_ids[i], card_type))
            filtered[n_filtered++] = card_ids[i];
    LookPool *lp = &g->look_tx.pool[who];
    if (rb_ability_debug_enabled())
        RB_DEBUG_LOG( "[SELECT_POOL] source='%s' who=%d lp_n_before=%d n_cards=%d n_filtered=%d\n",
                source, who, lp->cards.n, n_cards, n_filtered);
    rb_i16vec_clear(&lp->cards); lp->from_deck = 0; lp->owner = who;
    for (int i = 0; i < n_filtered; i++)
        rb_i16vec_push(&lp->cards, filtered[i]);
    /* look.rs::clamp_select_count (look.rs:471-483) — an empty pool, a zero
       count, or a distinct shortfall offers nothing at all (Q118). */
    if (count == 0 || lp->cards.n == 0) return;
    if (e->distinct_flag && lp->cards.n < count) return;
    if (count > lp->cards.n) count = lp->cards.n;
    /* look.rs:751-756: 「N枚まで」 (max) is "up to N" — rule 1.3.5 makes 0 a
       legal choice, so a max select always offers the skip just like an
       optional one. */
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, source, NULL, count,
                   (is_optional || rbe_max_bool(e)) ? 1 : 0, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_i16vec_reserve(&g->queue.pending.filtered_indices, lp->cards.n);
    for (int i = 0; i < lp->cards.n; i++) rb_i16vec_push(&g->queue.pending.filtered_indices, i);
    /* Snapshot the SelectionContext so rb_look_resume re-validates the pick
       against this effect's own filter rather than whatever the previous
       choice left behind (a stale resume_filter_heart of 0 reads as
       "heart00 only" and rejects every card). */
    rb_choice_set_str(&g->queue.pending.filter_group, NULL);
    g->queue.pending.filter_heart = -1;
    const char *grp = rbe_group_names_str(e);
    if (grp) rb_choice_set_str(&g->queue.pending.filter_group, grp);
    rb_resolver_set_filter_group(g, rb_cstr(g->queue.pending.filter_group));
    rb_resolver_set_filter_heart(g, g->queue.pending.filter_heart);
    g->queue.pending.resume_route = RB_RESUME_LOOK_POOL;
    {
        AbilityEffect *parked = look_park_select(g, e);
        rb_resolver_set_resume_eff(g, parked);
    }
    g->queue.pending.is_select_action = 1;
    g->look_tx.pool_select_offered = 0;
     if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, actor);
}

/* -- execute_look_and_select -- */
static const char *look_filter_card_type(const AbilityEffect *effect)
{
    if (!effect) return NULL;
    if (effect->card_type_field[0]) return effect->card_type_field;
    return rbe_card_type_str(effect);
}

/* ── CardFilter parity helpers (util.rs::CardFilter) ──────────────────────
   The looked-at pool narrowing used to re-implement only six of the filter
   fields. Everything below ports the remaining ones so a look-and-select
   narrows exactly like util.rs::CardFilter::matches. */

/* util.rs:1484-1499 check_group — `group` is group_names[0] and `groups` is the
   WHOLE list; a card passes when either matches. The wire frequently carries a
   comma list with the same group twice (「μ's,μ's'」), so handing the raw string
   to the single-value matcher rejected every card and the pool was discarded
   without ever offering a pick. */
static int look_group_list_matches(int cid, const char *group_list)
{
    const char *tokens[16];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(char, buffer, 512);
    if (!buffer) return 0;
#else
    char buffer[512];
#endif
    int n = look_split_list(group_list, tokens, 16, buffer,
#ifdef RB_PROFILE_TIGHT
                            512
#else
                            sizeof(buffer)
#endif
                            );
    if (n <= 0) return 1;
    for (int i = 0; i < n; i++)
        if (rb_card_matches_group_str(cid, tokens[i])) return 1;
    return 0;
}

/* util.rs:1310-1321 any_trigger — the resolved trigger text STARTS WITH the
   wanted label (「常時」 is a prefix of 「常時:...」). */
static int look_ability_has_trigger(const GameState *g, int cid, const char *wanted)
{
    size_t len = wanted ? strlen(wanted) : 0;
    if (!len) return 0;
    int n = rb_card_num_abilities((uint32_t)cid);
    for (int i = 0; i < n; i++) {
        const Ability *ab = rb_card_ability_get((uint32_t)cid, i);
        if (!ab) continue;
        if (ab->triggers && !strncmp(ab->triggers, wanted, len)) return 1;
    }
    return 0;
}

/* util.rs:1290-1318 card_passes_ability_filter. `require_ability` selects
   Unconstrained::RequireAbility (the or_ability_filters branch shape): a filter
   name with no trigger list then resolves to "has an ability at all". */
enum { RB_LOOK_AF_NONE = 0, RB_LOOK_AF_NO_ABILITY, RB_LOOK_AF_HAS_ABILITY,
       RB_LOOK_AF_NO_ABILITY_TYPE, RB_LOOK_AF_HAS_ABILITY_TYPE };
static const RbLookWirePair s_look_ability_filter_table[] = {
    { "has_ability",      RB_LOOK_AF_HAS_ABILITY },
    { "has_ability_type", RB_LOOK_AF_HAS_ABILITY_TYPE },
    { "no_ability",       RB_LOOK_AF_NO_ABILITY },
    { "no_ability_type",  RB_LOOK_AF_NO_ABILITY_TYPE },
};
static int look_ability_filter_passes(const GameState *g, int cid,
                                      const char *ability_filter,
                                      const char *const *triggers, int n_triggers,
                                      int require_ability)
{
    int has_ability = rb_card_num_abilities((uint32_t)cid) > 0;
    int unconstrained = require_ability ? has_ability : 1;
    int afk = look_wire_lookup(ability_filter, s_look_ability_filter_table, 4,
                               RB_LOOK_AF_NONE);
    switch (afk) {
    case RB_LOOK_AF_NO_ABILITY:
        return !has_ability;
    case RB_LOOK_AF_HAS_ABILITY:
        return has_ability;
    case RB_LOOK_AF_NO_ABILITY_TYPE:
        if (n_triggers > 0) {
            for (int i = 0; i < n_triggers; i++)
                if (look_ability_has_trigger(g, cid, triggers[i])) return 0;
            return 1;
        }
        return unconstrained;
    case RB_LOOK_AF_HAS_ABILITY_TYPE:
        if (n_triggers > 0) {
            for (int i = 0; i < n_triggers; i++)
                if (look_ability_has_trigger(g, cid, triggers[i])) return 1;
            return 0;
        }
        return unconstrained;
    default:
        return 1;   /* an unrecognised name constrains nothing */
    }
}

/* Read `"key":"value"` out of a JSON fragment into caller-owned `out`. */
static int look_json_field(const char *json, const char *key, char *out, size_t cap)
{
    char pattern[64];
    snprintf(pattern, sizeof(pattern), "\"%s\"", key);
    const char *p = strstr(json, pattern);
    if (!p) return 0;
    p += strlen(pattern);
    while (*p && *p != ':') {
        if (*p == ',') return 0;
        p++;
    }
    if (*p != ':') return 0;
    p++;
    while (*p == ' ' || *p == '"') p++;
    size_t n = 0;
    while (*p && *p != '"' && n + 1 < cap) out[n++] = *p++;
    out[n] = 0;
    return n > 0;
}

/* Copy `src` into `dst`, dropping one surrounding pair of JSON quotes. The
   or_ability_filters trigger list is JSON, so its tokens arrive quoted while
   the plain extras (`ability_filter_triggers`, `group_names`) do not. */
static void look_copy_unquoted(char *dst, size_t cap, const char *src)
{
    size_t len = src ? strlen(src) : 0;
    if (len >= 2 && src[0] == '"' && src[len - 1] == '"') { src++; len -= 2; }
    if (len >= cap) len = cap - 1;
    char tmp[64];
    if (len > sizeof(tmp)) len = sizeof(tmp) - 1;
    memcpy(tmp, src, len);          /* src may BE dst — never memcpy onto itself */
    tmp[len] = 0;
    memcpy(dst, tmp, len + 1);
}

typedef struct {
    char ability_filter[32];
    const char *triggers[4];
    char trigger_store[4][48];
    int n_triggers;
} LookAbilityBranch;

/* util.rs:1530-1538 or_ability_filters — a JSON array of branches, each
   {"$variant":N,"$fields":{"ability_filter":"...","ability_filter_triggers":[...]}}.
   A card passes when ANY branch matches. */
static int look_parse_or_ability_filters(const char *json, LookAbilityBranch *out, int max)
{
    int n = 0;
    if (!json || !*json) return 0;
    const char *p = json;
    while (n < max) {
        const char *obj = strchr(p, '{');
        if (!obj) break;
        /* The fields all live inside the nested "$fields" object, so its
           closing brace is the end of every field we care about. */
        const char *end = strchr(obj, '}');
        if (!end) break;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, body, 768);
        if (!body) return n;
#else
        char body[768];
#endif
        size_t len = (size_t)(end - obj);
        if (len >= 768) len = 768 - 1;
        memcpy(body, obj, len);
        body[len] = 0;
        char af[32];
        if (look_json_field(body, "ability_filter", af, sizeof af) && *af) {
            LookAbilityBranch *b = &out[n];
            b->n_triggers = 0;
            snprintf(b->ability_filter, sizeof(b->ability_filter), "%s", af);
            const char *ta = strstr(body, "\"ability_filter_triggers\"");
            const char *lb = ta ? strchr(ta, '[') : NULL;
            const char *rb = lb ? strchr(lb, ']') : NULL;
            if (lb && rb && rb > lb + 1) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, list, 256);
                if (!list) return n;
#else
                char list[256];
#endif
                size_t ll = (size_t)(rb - lb - 1);
                if (ll >= 256) ll = 256 - 1;
                memcpy(list, lb + 1, ll);
                list[ll] = 0;
                const char *toks[4];
                b->n_triggers = look_split_list(list, toks, 4,
                                                b->trigger_store[0], sizeof(b->trigger_store[0]));
                if (b->n_triggers > 1) {
                    /* look_split_list tokenises one buffer; re-point the rest. */
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, all, 256);
                    if (!all) return n;
#else
                    char all[256];
#endif
                    snprintf(all, 256, "%s", list);
                    char *cursor = all;
                    for (int i = 0; i < b->n_triggers && i < 4; i++) {
                        char *comma = strchr(cursor, ',');
                        if (comma) *comma = 0;
                        look_copy_unquoted(b->trigger_store[i], sizeof(b->trigger_store[i]), cursor);
                        b->triggers[i] = b->trigger_store[i];
                        if (!comma) break;
                        cursor = comma + 1;
                    }
                } else if (b->n_triggers == 1) {
                    look_copy_unquoted(b->trigger_store[0], sizeof(b->trigger_store[0]), toks[0]);
                    b->triggers[0] = b->trigger_store[0];
                }
            }
            n++;
        }
        p = end + 1;
    }
    return n;
}

/* CardFilter::matches for the looked-at pool: rb_effect_filter_subset +
   rb_matching_ids, plus the terms RbCardFilter cannot carry yet
   (group_names list, exclude_group_names, or_ability_filters, card_property,
   multi-name characters). */
static int look_filter_matches(const GameState *g, const AbilityEffect *effect, int cid)
{
    if (!effect) return 1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return 0;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    rb_effect_filter_subset(effect, &f);

    /* util.rs:1821-1825 + check_group (util.rs:1484-1499) keep BOTH `group`
       (group_names.first()) and `groups` (the whole Vec); a card passes when it
       matches the first OR any entry of the list. RbCardFilter has no list
       member and util.c:1320-1324 keeps only the first, so a paired list like
       「μ's,μ's'」 — the shape that used to reject every card — would still be
       rejected centrally. The list is taken out of the filter and decided here.
       util.rs:1500-1506 exclude_group_names has no member at all and is counted
       by has_filter (util.rs:1429), so it is decided here too. */
    const char *group = rbe_group_names_str(effect);
    if (!group) group = rbe_group_str(effect);
    f.group[0] = '\0';
    f.has_group = 0;
    if (group && *group && !look_group_list_matches(cid, group)) return 0;
    const char *exclude_group = rbe_exclude_group_names_str(effect);
    if (exclude_group && *exclude_group && look_group_list_matches(cid, exclude_group)) return 0;

    /* util.rs:1836 heart_colors reaches CardFilter ungated; card.c:867-869 puts
       it behind `filter_targets_by_heart_colors`, which is the gate on
       filter_subset (card.rs:2415-2421), NOT on from_effect — so a
       look-and-select whose effect omits that flag would filter on nothing.
       The list is filled in here; `require_all_heart_colors` (util.rs:1837) and
       `heart_color_count` (util.rs:1838) come from the builder and are evaluated
       by the matcher (util.c:1371-1400), which is where the per-colour
       threshold twin of the deleted look_heart_count_for_threshold now lives. */
    const char *heart = rbe_heart_colors_str(effect);
    if (!heart) heart = rbe_heart_color_str(effect);
    f.n_heart_colors = 0;
    if (heart && *heart) {
        const char *colors[8];
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, buffer, 128);
        if (!buffer) return 0;
        const size_t buffer_sz = 128;
#else
        char buffer[192];
        const size_t buffer_sz = sizeof(buffer);
#endif
        int n_colors = look_split_list(heart, colors, 8, buffer, buffer_sz);
        for (int i = 0; i < n_colors && i < 8; i++)
            look_copy_unquoted(f.heart_colors[i], sizeof f.heart_colors[i], colors[i]);
        f.n_heart_colors = n_colors;
    }

    /* util.rs:1833 `characters` is a Vec<String> and matches() tests it with
       card_matches_characters (util.rs:1723-1731). RbCardFilter carries ONE
       comma-joined string and util.c:1356-1358 wraps it as a single name, so a
       multi-name card could never match it centrally. */
    f.has_characters = 0;
    const char *characters = rbe_characters_str(effect);
    if (characters && *characters) {
        const char *names[8];
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, buffer, 128);
        if (!buffer) return 0;
        const size_t buffer_sz = 128;
#else
        char buffer[256];
        const size_t buffer_sz = sizeof(buffer);
#endif
        int n_names = look_split_list(characters, names, 8, buffer, buffer_sz);
        if (n_names > 0 && !rb_card_matches_characters(cid, names, n_names)) return 0;
    }

    /* util.rs:1596-1601 any_trigger matches the trigger label with
       `starts_with`, not `contains`. util.c:1450-1452 uses strstr, so the
       central matcher would let 「常時:...」 satisfy a plain 「常時」 request
       (and vice versa). The prefix matcher stays. */
    f.ability_filter[0] = '\0';
    f.n_ability_filter_triggers = 0;
    /* util.rs:1291-1307 ability_filter, then util.rs:1631-1650 or_ability_filters
       (when branches are present they ARE the whole filter). or_ability_filters
       is a JSON array of branches (util.rs:1881) that RbCardFilter does not
       carry and the central matcher has no term for — util.rs:1443 counts it in
       has_filter — so it is still the only place in the engine that honours it. */
    const char *ability_filter = rbe_ability_filter_str(effect);
    if (ability_filter && *ability_filter) {
        const char *triggers[4];
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_2D(char, trigger_store, 4, 48);
        if (!trigger_store) return 0;
#else
        char trigger_store[4][48];
#endif
        int n_triggers = 0;
        const char *trig_list = rbe_ability_filter_triggers_str(effect);
        if (trig_list && *trig_list) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, buffer, 128);
            if (!buffer) return 0;
            const size_t buffer_sz = 128;
#else
            char buffer[256];
            const size_t buffer_sz = sizeof(buffer);
#endif
            const char *toks[4];
            n_triggers = look_split_list(trig_list, toks, 4, buffer, buffer_sz);
            if (n_triggers > 1) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, all, 128);
                if (!all) return 0;
                const size_t all_sz = 128;
#else
                char all[256];
                const size_t all_sz = sizeof(all);
#endif
                snprintf(all, all_sz, "%s", trig_list);
                char *cursor = all;
                for (int i = 0; i < n_triggers && i < 4; i++) {
                    char *comma = strchr(cursor, ',');
                    if (comma) *comma = 0;
                    snprintf(trigger_store[i], sizeof(trigger_store[i]), "%.*s",
                             (int)(sizeof(trigger_store[i]) - 1), cursor);
                    triggers[i] = trigger_store[i];
                    if (!comma) break;
                    cursor = comma + 1;
                }
            }
        }
        if (!look_ability_filter_passes(g, cid, ability_filter, triggers, n_triggers, 0)) return 0;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(LookAbilityBranch, branches, 8);
    if (!branches) return 0;
#else
    LookAbilityBranch branches[8];
#endif
    int n_branches = look_parse_or_ability_filters(rbe_or_ability_filters_str(effect),
                                                   branches, 8);
    if (n_branches > 0) {
        int passes = 0;
        for (int i = 0; i < n_branches; i++)
            if (look_ability_filter_passes(g, cid, branches[i].ability_filter,
                                           branches[i].triggers,
                                           branches[i].n_triggers, 1)) { passes = 1; break; }
        if (!passes) return 0;
    }

    /* util.rs:1654-1673 check_card_property — checked LAST, after the ability
       filter, and `negation` inverts it. card.c:908-911 populates the member and
       util.c:42-46 reads it, both behind RB_CARD_FILTER_CARD_PROPERTY, which no
       build defines; the test therefore still lives here. */
    const char *card_property = rbe_card_property_str(effect);
    if (card_property && *card_property) {
        int negate = rbe_negation_int(effect) != 0;
        Card c;
        const Card *cp = rb_decode_card_by_index((uint32_t)cid, &c) ? &c : NULL;
        int passes = rb_check_card_property(card_property, negate, cp);
        if (cp) rb_free_card(&c);
        if (!passes) return 0;
    }

    /* util.rs:1315-1316 cost_total and util.rs:1327-1332 current_blade_limit are
       deliberately NOT matches() terms — Rust applies cost_total after
       selection and the blade bound via filter_current_blade, which needs the
       modifier table matches() has no access to. card.c:922-925 / :937 fill both
       regardless, so they are switched off here rather than silently narrowing
       every looked-at card.
       util.rs:1848-1852 pins exclude_self to Some(-1), so check_exclude_self
       (util.rs:1448-1456) rejects nothing at all; the old
       `cid == g->activating_card` compare here was a divergence, not a fix. */
    f.has_cost_total = 0;
    f.has_blade_limit = 0;
    (void)g;

    int one[1];
    int hit[1];
    one[0] = cid;
    int ok = rb_matching_indices_filter(&f, one, 1, hit, 1) == 1;
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[LOOK_FILTER] cid=%d ok=%d ct='%s' cost=%d/%d blade=%d/%d grp=%d chars=%d\n",
                cid, ok, f.card_type, f.has_cost_limit, f.cost_limit,
                f.has_blade_limit, f.blade_limit, f.has_group, f.has_characters);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    return ok;
}

static int look_select_matches(GameState *g, const AbilityEffect *select, int cid)
{
    if (!select) return 1;
    if (select->n_options > 0) {
        for (int i = 0; i < select->n_options; i++)
            if (look_filter_matches(g, select->options[i], cid)) return 1;
        return 0;
    }
    return look_filter_matches(g, select, cid);
}

/* The parent look_and_select effect of an open or_card_types gate, so the
   answer can re-enter the select half without repeating the look.
   R3e-3: lives on GameState.look_tx.or_parent. */
/* Set while the gate answer re-enters rb_effect_look_and_select: the look half
   must not run again (the pool is already filled and must not be reset).
   R3e-3: lives on GameState.look_tx.or_resume. */

void rb_look_resume_or_gate(GameState *g, int actor);

static void look_discard_unmatched(GameState *g, int owner, AbilityEffect *select,
                                   AbilityEffect *parent)
{
    if (!g || owner < 0 || owner >= 2) return;
    LookPool *pool = &g->look_tx.pool[owner];
    /* look.rs:67-97 resolve_remainder_destination — the select action's own
       remainder_destination / discard_remaining first, the enclosing
       look_and_select second, absent discard_remaining meaning discard. */
    const char *remainder = select ? rbe_remainder_destination_str(select) : NULL;
    if ((!remainder || !*remainder) && parent)
        remainder = rbe_remainder_destination_str(parent);
    int discard_remaining = -1;
    if (select && rbe_discard_remaining_has(select))
        discard_remaining = rbe_discard_remaining_int(select) != 0;
    if (discard_remaining < 0 && parent && rbe_discard_remaining_has(parent))
        discard_remaining = rbe_discard_remaining_int(parent) != 0;
    if (discard_remaining < 0) discard_remaining = 1;
    const char *dest_zone = (remainder && *remainder)
                                ? remainder : (discard_remaining ? "discard" : "deck_top");
    int cards[MAX_LOOKED];
    int n = 0;
    for (int i = 0; i < pool->cards.n && n < MAX_LOOKED; i++) cards[n++] = pool->cards.v[i];
    rb_i16vec_clear(&pool->cards);
    /* look.rs:106-125 place_and_record_looked_at_pool — place every card with
       place_card_in_zone and hand the batch to finalize_card_movement. A bare
       waitroom.add_card records no movement event, so each_time watchers
       (e.g. 葉月 恋 ab#1, PL!SP-bp5-005-R＋) never saw the zero-match discard. */
    for (int i = 0; i < n; i++)
        rb_place_card_in_zone(g, owner, cards[i], dest_zone, -1);
    if (discard_remaining) {
        const char *source = pool->origin[0] ? pool->origin : "deck_top";
        rb_move_finalize_card_movement(g, owner, cards, n, dest_zone, source, NULL, NULL);
        rb_trigger_auto_abilities_for_movement(g, owner);
    }
    if (parent && parent->followup_action)
        rb_execute_effect_ex(g, owner, parent->followup_action,
                             rb_resolver_resume_host(g) >= 0 ? rb_resolver_resume_host(g) : -1);
}

void rb_effect_look_and_select(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    AbilityEffect *look_action = e->look_action;
    if (!look_action && e->n_child > 0) look_action = e->child[0];
    AbilityEffect *select_action = e->select_action;
    if (!select_action && e->n_child > 1) select_action = e->child[1];
    int who = look_target_player(g, actor, look_action ? look_action : e);
    if (!g->look_tx.or_resume && look_action) {
        if (rb_effect_action_str(look_action) && rb_effect_action_type(look_action) == RB_ACTION_LOOK_AT) {
            look_at_fetch(g, actor, look_action);
            who = look_target_player(g, actor, look_action);
        } else {
            rb_execute_effect_ex(g, actor, look_action, g->activating_card);
            if (rb_has_pending_choice(g)) return;
            who = rb_target_player_is(look_action->target, RB_TARGET_OPPONENT)
                      ? actor ^ 1
                      : actor;
        }
    }
    if (!select_action) return;
    /* look.rs::handle_or_card_types -- 「live_card or member_card」 is asked
       BEFORE the looked-at filter runs, and the answer decides the type. The
       gate lived only in rb_effect_select, which this path never reaches, so
       PL!S-pb1-015-N never offered it and then filtered nothing. */
    if (!g->look_tx.or_answer[0]) {
        const char *types[8]; char tbuf[128];
        int nt = look_or_card_types(select_action, types, 8, tbuf, sizeof tbuf);
        if (nt > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_CHOICE_VAR(ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch __attribute__((cleanup(rb_choice_cleanup))) = {0};
#endif
            ch.kind = RB_CHOICE_SELECT_TARGET;
            rb_choice_set_str(&ch.target, "or_card_types");
            ch.count = 1;
            for (int i = 0; i < nt && i < 8; i++)
                rb_strvec_push_dup(&ch.heart_options, types[i]);
            ch.actor = actor;
            rb_choice_set_description(&ch, "Choose a card type");
            rb_queue_pause_for_choice(g, &ch);
            rb_look_set_or_parent(g, e);
            rb_resolver_set_resume_eff(g, e);
            return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    }
    /* The answer decides the type filter; apply it to a shallow owned copy so
       the decoded tree stays untouched (look.rs::handle_or_card_types).
       PERSISTENT, not a stack local: below, select_action (possibly this copy)
       is parked into rb_resolver_resume_eff(g) and g->look_tx.pending_select, which are
       read on a LATER resume -- after this frame is gone. A stack copy left
       those slots pointing at dead stack, which is the RB_MAX_ZONE=128 crash
       (resume_eff's extras read as garbage). One prompt is parked at a time. */
    if (g->look_tx.or_answer[0]) {
        /* R4c: the override used to be a file-static AbilityEffect shared by
           every GameState. Only the inline card_type_field changes; its strings
           and children stay borrowed from the immutable/arena-owned source, so
           a shallow arena root suffices (no recursive deep clone). */
        AbilityEffect *ov = rb_effect_arena_borrow(g, select_action);
        if (ov) {
            size_t n = strlen(g->look_tx.or_answer);
            if (n >= sizeof ov->card_type_field) n = sizeof ov->card_type_field - 1;
            memcpy(ov->card_type_field, g->look_tx.or_answer, n);
            ov->card_type_field[n] = '\0';
            select_action = ov;
        }
    }
    LookPool *pool = &g->look_tx.pool[who];
    int filtered[MAX_LOOKED];
    int n_filtered = 0;
    for (int i = 0; i < pool->cards.n && n_filtered < MAX_LOOKED; i++)
        if (look_select_matches(g, select_action, pool->cards.v[i]))
            filtered[n_filtered++] = i;
    if (rb_debug_enabled("RB_MOVE_DEBUG")) {
        RB_DEBUG_LOG( "[LOOK_SELECT] host=%d who=%d pool_n=%d n_filtered=%d opt=%d count=%d\n",
                g->activating_card, who, pool->cards.n, n_filtered,
                select_action->is_optional, select_action->count);
        for (int i = 0; i < pool->cards.n; i++) {
            Card cc; const char *no = "?";
            if (rb_decode_card_by_index((uint32_t)pool->cards.v[i], &cc)) {
                no = rb_card_string(cc.card_no_idx); rb_free_card(&cc);
            }
            RB_DEBUG_LOG( "  [LOOK_POOL] i=%d cid=%d no=%s match=%d\n", i, pool->cards.v[i], no,
                    look_select_matches(g, select_action, pool->cards.v[i]));
        }
    }
    if (n_filtered == 0) {
        look_discard_unmatched(g, who, select_action, e);
        return;
    }
    /* Q362 (look.rs:174-177): per-unit LookAndSelect scales the LOOK count
       only -- the take count is never scaled. */
    int count = select_action->count >= 0 ? select_action->count : 1;
    int any_number = rbe_any_number_bool(select_action);
    int is_max = rbe_max_bool(select_action);
    int is_optional = select_action->is_optional;
    int max_select = any_number ? n_filtered : (count < n_filtered ? count : n_filtered);
    const char *card_type = look_filter_card_type(select_action);
    look_capture_select_facts(g, who, select_action);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "looked_at", card_type,
                   max_select, is_optional || is_max || any_number, NULL);
    rb_i16vec_assign_int(&g->queue.pending.filtered_indices, filtered, n_filtered);
    const char *group = rbe_group_names_str(select_action);
    if (!group) group = rbe_group_str(select_action);
    rb_resolver_set_filter_group(g, group);
    if (group)
        rb_choice_set_str(&g->queue.pending.filter_group, group);
    const char *heart = rbe_heart_colors_str(select_action);
    if (!heart) heart = rbe_heart_color_str(select_action);
    /* A flat RbChoice can only carry ONE heart colour. `heart_colors` on the
       wire is a LIST ("heart02,heart04,heart05"), and rb_parse_heart_color on
       the joined string matches nothing and returns heart00 — which then read as
       "pink only" and rejected every pick. Only collapse a genuine single-token
       value; the multi-colour AND/OR gate already ran through
       look_select_matches and is carried by pending.filtered_indices. */
    int heart_color = -1;
    if (heart && *heart && !strchr(heart, ',')) heart_color = rb_parse_heart_color(heart);
    g->queue.pending.filter_heart = heart_color;
    rb_resolver_set_filter_heart(g, heart_color);
    if (rbe_cost_limit_has(select_action)) {
        g->queue.pending.cost_limit = rbe_cost_limit_int(select_action);
        const char *operator_text = rbe_cost_limit_operator_str(select_action);
        if (!operator_text) operator_text = rbe_operation_str(select_action);
        if (operator_text)
            rb_choice_set_str(&g->queue.pending.cost_limit_op, operator_text);
    }
    g->queue.pending.is_reveal = rbe_reveal_bool(select_action);
    { char tpidbuf[16]; snprintf(tpidbuf, sizeof tpidbuf, "p%d", who + 1);
      rb_choice_set_str(&g->queue.pending.target_player_id, tpidbuf); }
    g->queue.pending.look_owner = who;
    {
        AbilityEffect *parked_followup = look_park_followup(g, e->followup_action);
        g->queue.pending.after_look = parked_followup;
    }
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.pending.resume_route = RB_RESUME_LOOK_POOL;
    {
        AbilityEffect *parked_select = look_park_select(g, select_action);
        rb_resolver_set_resume_eff(g, parked_select);
    }
    g->queue.pending.is_select_action = 1;
    g->look_tx.pool_select_offered = 1;
    
    if (rb_resolver_resume_host(g) < 0) rb_resolver_set_resume_host(g, -1);
}

/* Answer path for the or_card_types gate: re-enter the select half of the
   parent look_and_select with the chosen type (look.rs::handle_or_card_types
   sets the answer and resumes the same effect). The look half is skipped by
   g->look_tx.or_resume so the already-filled pool is not reset. The parent comes
   from g->look_tx.or_parent, not queue.resume_eff: the generic answer path clears
   resume_eff before the SelectTarget dispatch. */
void rb_look_resume_or_gate(GameState *g, int actor)
{
    AbilityEffect *parent = (AbilityEffect *)g->look_tx.or_parent;
    if (!g || !parent) return;
    g->look_tx.or_resume = 1;
    if (rb_effect_action_type(parent) == RB_ACTION_LOOK_AND_SELECT ||
        parent->look_action || parent->select_action) {
        rb_effect_look_and_select(g, actor, parent);
    } else if (rb_effect_action_type(parent) == RB_ACTION_SELECT) {
        /* Rust handle_choice_string_selection (conditional_on.rs:295-303):
           `existing.push(owner.parent.clone()); set_pending_actions(existing);
           resume_pending_actions()`. The parent select re-enters AFTER the
           sequential tail parked when the gate paused (reveal, move_cards,
           move_cards) and re-prompts with the chosen type (q166 traces:
           PD none -> SelectCard:1). Appending an owned clone to the entry's
           pending list mirrors that order; the tail runner executes it. */
        AbilityEffect *rest[1];
        rest[0] = parent;
        rb_queue_extend_pending_actions(g, rest, 1);
    } else {
        /* Rust handle_choice_string_store only stores the chosen type and
           calls resume_pending_actions; no pending action is parked for a
           move_cards effect, so the move is not re-executed (PR027 trace). */
        rb_resolver_set_resume_eff(g, NULL);
    }
    g->look_tx.or_resume = 0;
    g->look_tx.or_parent = NULL;
}