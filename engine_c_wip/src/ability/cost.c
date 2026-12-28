/* cost.c — complete translation of engine/src/ability/cost.rs
   Mirrors pay_deferred_costs, validate_cost, pay_cost, pay_cost_inner,
   handle_optional_cost_payment, handle_pay_cost_all_discard,
   get_change_state_candidates, has_skip_prompt, pay_cost_move_cards,
   pay_cost_change_state. */

#include "rabuka_internal.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
/* Defined in core/game_state_abilities.c (not exported in rabuka.h): the
   ability master seat, entry player_id first then activating-card owner. */
extern int rb_resolve_master_id(const GameState *g);
/* ── Resolver-local state (mirrors AbilityResolver fields not in GameState) ──
   Deferred sub-costs live in GameState::queue (owned deep clones) so they
   survive across choice pauses and cannot dangle when the caller's tree is
   freed — mirrors Rust AbilityResolver.pending_deferred_costs. */
/* Rust's `Option<i16>` has two states at this boundary and the C needs both
   spelled apart, because -1 already means "no activating card" in GameState:
     RB_ACTIVATING_NONE     — Rust's None
     RB_ACTIVATING_DERIVED  — "reconstruct it the way pay time does", i.e.
                              handlers.rs:185-187 passing `gs.activating_card`
                              through cost_self_activating_card. */
#define RB_ACTIVATING_NONE    (-1)
#define RB_ACTIVATING_DERIVED (-1000)

/* R3e-2: all cost.c transients now live on GameState.cost_tx; no file-static
   gameplay state remains here. */
void rb_cost_tx_reset(GameState *g) {
    if (!g) return;
    if (g->cost_tx.seq_resume) rb_effect_free(g->cost_tx.seq_resume);
    if (g->cost_tx.parked) rb_effect_free(g->cost_tx.parked);
    memset(&g->cost_tx, 0, sizeof(g->cost_tx));
    g->cost_tx.deferred_host = -1;
}
void rb_seq_cost_clear(GameState *g) {
    if (!g) return;
    if (g->cost_tx.seq_resume) {
        rb_effect_free(g->cost_tx.seq_resume);
        g->cost_tx.seq_resume = NULL;
    }
    g->cost_tx.seq_index = 0;
}

/* ── C6: the reader `s_stage_select_intent` never had ──────────────────────
 *
 * MEASURED before this change (bash tools/zz_refs.sh s_stage_select_intent):
 * 3 occurrences, all of them a WRITE or the declaration -- 0 readers. The two
 * writers are the two `pay_cost_change_state` / gated-change_state producers
 * that open a stage prompt, cost.c:1636 and cost.c:2321, and they are Rust's
 * handlers.rs:965-966 and :1571-1572:
 *     self.awaiting.stage_select_intent =
 *         Some(crate::ability::types::StageSelectIntent::ChangeStateWait);
 *
 * Rust READS it at exactly one place, choice.rs:2174, and TAKES it there
 * (`.take()`), inside handle_stage_selection's `is_select_action` branch:
 *     match self.awaiting.stage_select_intent.take() {
 *         Some(StageSelectIntent::ChangeStateWait) => { if !cards.is_empty()
 *             && entry.effect_started == false { wait each card; push
 *             last_cost_waited_members } }
 *         ...
 *         None => {}
 *     }
 *
 * Until now the C answered such a prompt by GUESSING the intent from the
 * prompt's own mark -- choice.c:1938 `!strcmp(ch->target, "change_state")` --
 * and neither cost.c producer writes `pending.target` at all, so both prompts
 * reached handle_stage_selection with an EMPTY target, failed that test, and
 * fell into the move-to-destination arm: the members the player picked to be
 * put to WAIT were moved to the resume effect's destination instead.
 *
 * This accessor is the reader. `take` semantics are Rust's own (`.take()`
 * leaves None behind), so a stale intent cannot be applied twice, and it is
 * consumed by rb_resolver_handle_stage_selection before any other stage arm
 * can see it. Returns 1 for ChangeStateWait, which is the only intent the two
 * cost.c producers set; a producer for another intent must add its own value
 * here rather than reusing this one. */
int rb_cost_take_stage_select_intent(GameState *g)
{
    if (!g) return 0;
    int v = g->cost_tx.stage_select_intent;
    g->cost_tx.stage_select_intent = 0;
    return v;
}

/* Producer-side writer (Rust sets `awaiting.stage_select_intent` at the prompt
   site, energy.rs:462-463). Values are documented at the header declaration. */
void rb_cost_set_stage_select_intent(GameState *g, int v)
{
    if (g) g->cost_tx.stage_select_intent = v;
}

/* ── "the optional cost was declined" latch ──
   Every auto-decline site in this file mirrors Rust's
   `entry.cost_paid = true; entry.optional_cost_result = Some(false);`
   (handlers.rs:326/363/520/536/1082/1125). Rust turns that flag into a hard
   stop: `optional_cost_skip_gate` (engine/src/ability/gates.rs:195-213) is a
   POST_COST_GATE, so resolve_ability:1193-1199 returns before
   run_ability_effect and the ability's EFFECT never runs.

   The C records the flag on the current QUEUE entry, but the inline 登場 loop
   in engine.c resolves the debut cost without an entry of its own — so the
   verdict vanished there and the effect ran anyway. The same latch is exposed
   through rb_cost_optional_skipped() so that loop can honour the gate. */
/* R3e-2: s_cost_optional_skipped lives on GameState.cost_tx. */

/* ── host of the in-flight deferred cost batch ──
   A SequentialCost that defers a binary leg (handlers.rs:980-984) parks a
   clone in `pending_deferred_costs` and pays it only from the choice epilogue
   (choice.rs:189 / :880), i.e. AFTER the play action has returned and after
   engine.c restored g->activating_card. Rust keeps `gs.activating_card`
   published for that whole window (resolver.rs:1161 sets it,
   finish_ability_resolution:1091 clears it, and the choice round-trip happens
   in between), so the deferred 「このメンバーをウェイトにし」 leg still resolves
   self_cost against the member that was just placed. Capture the card when the
   batch is opened and republish it around rb_pay_deferred_costs so the C keeps
   the same window. Now stored on GameState.cost_tx.deferred_host. */

int rb_cost_optional_skipped(GameState *g) {
    return g ? g->cost_tx.optional_skipped : 0;
}

/* cost_auto_decline — the single spelling of "this optional cost resolved as a
   skip": latch it, mark the queue entry when there is one, and report success
   (Rust returns Ok(()) for a skip; it is NOT a payment failure). */
static int cost_auto_decline(GameState *g) {
    g->cost_tx.optional_skipped = 1;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        g->queue.entries[g->queue.cur].cost_paid = 1;
        g->queue.entries[g->queue.cur].optional_cost_result = 0;
    }
    return 1;
}

/* forward: alloc.c owns the effect-tree clone/free pair */
AbilityEffect *rb_effect_deep_clone(const AbilityEffect *src);
void rb_effect_free(AbilityEffect *e);
/* forward: bag helpers are defined at the bottom of this file */
static void bag_push(RbBag *b, int c);
/* forward: ability_queue.c */
int rb_queue_current_entry(const GameState *g);

/* ── rb_record_cost_paid (game_state/mod.rs:404-414) ──────────────────────────
   The ONLY writer of `cards_paid_cost_this_turn`, and it had none tree-wide:
   core/modifiers.c:780-833 documents the body but explicitly leaves it
   uncompiled ("the one caller is the thing that has to be written first").
   Both of the callers that live in THIS file now exist, so the body is
   compiled here rather than in a file this change does not own.

   A SET, not a tally (mod.rs:397-398): the clause it feeds is 「このメンバーが、
   自分のカードの能力のコストを支払うため」 (PL!-pb2-021-N 南ことり) — "paid at
   least once this turn" — so two payments by the same member must still read as
   one card.

   Rust call sites, of five:
     handlers.rs:1389  accept_optional_move_cost   — LANDED below
     handlers.rs:1477  handle_optional_cost_payment— LANDED below
     choice.rs:734 / :763 / :948                    — still missing (choice.c) */
void rb_record_cost_paid(GameState *g) {
    if (!g) return;
    int cur = rb_queue_current_entry(g);
    if (cur < 0 || cur >= g->queue.n_entries) return;
    int cid = g->queue.entries[cur].card_id;
    if (cid < 0) return;
    for (int i = 0; i < g->n_cards_paid_cost_this_turn; i++)
        if (g->cards_paid_cost_this_turn[i] == cid) return;
    if (g->n_cards_paid_cost_this_turn < (int)(sizeof(g->cards_paid_cost_this_turn) /
                                               sizeof(g->cards_paid_cost_this_turn[0])))
        g->cards_paid_cost_this_turn[g->n_cards_paid_cost_this_turn++] = cid;
}

/* ── effect-field helpers (mirrors AbilityEffect::*_any() getters) ── */
static int eff_bool(const AbilityEffect *e, const char *k, int dflt) {
    const char *v = rb_effect_extra(e, k);
    if (!v || !*v) return dflt;
    return !strcmp(v, "true") || !strcmp(v, "1");
}

/* ── cost_card_type_any -- Rust `cost.card_type_any()` ────────────────────────
   `card_type` is a TYPED field, not a raw string. Rust:
     effect_decoder_gen.rs `"card_type" => { ek.card_type = bc.read_card_type_value(); .. }`
     read_card_type_value is `CardType::from_card_str(get_string(idx)?)`, and
     core/card.rs `from_card_str` has exactly three arms with the miss arm
     `_ => None` (core/card.rs:50-57), so `AbilityEffect::card_type` is
     `Option<CardType>` and the raw spelling CANNOT survive the decode.
     `as_card_str` (core/card.rs:58-64) returns "member_card" / "live_card" /
     "energy_card" -- byte-for-byte what `card_type_field` already holds.

   THE BUG THIS REPLACES: all TEN cost handlers in this file read
   `rb_effect_extra(<cost>, "card_type")`, and vm.c's decode arm for `card_type`
   (vm.c:1098-1112) `continue`s after writing the STRUCT FIELD, so the extras
   table never holds a `card_type` at all. Measured with the engine's own
   decoder over the whole corpus: `extra_present = 0` at all three of the sites
   the census could classify by kind (pay_cost_inner/Reveal 27 cost nodes,
   pay_cost_move_cards 459, pay_cost_change_state 124) and 0 of the 3465 effect
   nodes. Every one of those filters therefore answered "no card_type", i.e. it
   was INERT, while 23 Reveal / 113 move_cards / 124 change_state cost nodes DO
   carry a real one in `card_type_field`.

   The vm.c note records the same thing from the producer's side: the extras
   fallback that core/card.c:959 and dynamic_count.c:655 still read
   (`card_type_field[0] ? field : fx_extra(e, "card_type")`) is already dead and
   stays dead, because Rust drops the raw string too. */
static const char *cost_card_type_any(const AbilityEffect *e) {
    return (e && e->card_type_field[0]) ? e->card_type_field : NULL;
}

/* Rust `cost.cost_values_any()`: an Option<Vec<u8>> decoded from the wire key
   `cost_values` (effect_decoder_gen.rs:130). The C decoder stores it in the
   typed filter_cost_values field (vm.c:863-864) and does NOT retain it as an
   extras row, so reading rb_effect_extra("cost_values") always saw NULL and
   every reveal cost matched every hand card. */
static int cost_values_any(const AbilityEffect *e, int *out, int max) {
    if (!e || !out || max <= 0) return 0;
    int n = 0;
    if (e->n_filter_cost_values > 0) {
        for (int i = 0; i < e->n_filter_cost_values && n < max; i++)
            out[n++] = e->filter_cost_values[i];
        return n;
    }
    const char *csv = rbe_cost_values_str(e);
    if (!csv || !*csv) return 0;
    char vbuf[256];
    snprintf(vbuf, sizeof vbuf, "%s", csv);
    char *tok = strtok(vbuf, ",");
    while (tok && n < max) {
        out[n++] = atoi(tok);
        tok = strtok(NULL, ",");
    }
    return n;
}

/* ── cost_distinct_type -- Rust `cost.distinct_any()` ────────────────────────
   core/card.rs:1977-1979:
       pub fn distinct_any(&self) -> Option<DistinctType> {
           self.kind.as_deref()?.filter()?.distinct.as_deref().copied()
       }
   and core/card.rs:2809-2816:
       pub enum DistinctType {
           #[serde(rename = "card_name")] CardName,
           #[serde(rename = "true")]      True,
           #[serde(rename = "distinct")]  Distinct,
       }
   The serde renames are LOWERCASE and they are what the wire carries, so the
   comparison is against "card_name" / "true" / "distinct". util.rs:2827-2832
   then asks only whether any of the three is set:
       matches!(distinct,
           Some(DistinctType::CardName) | Some(DistinctType::True)
                                    | Some(DistinctType::Distinct)) */
static RbDistinctType cost_distinct_type(const AbilityEffect *e) {
    const char *d = e ? rbe_distinct_str(e) : NULL;
    if (!d) return RB_DISTINCT_NONE;
    if (!strcmp(d, "card_name")) return RB_DISTINCT_CARDNAME;
    if (!strcmp(d, "true"))     return RB_DISTINCT_TRUE;
    if (!strcmp(d, "distinct")) return RB_DISTINCT_DISTINCT;
    return RB_DISTINCT_NONE;
}

/* ── cost_dedupe_indices_by_name ──
   Rust, the LAST statement of hand_cost_matching_indices
   (engine/src/ability/cost/handlers.rs:476-480):
       let indices = if crate::ability::util::distinct_should_dedupe(cost.distinct_any()) {
           crate::ability::util::dedupe_by_normalized_name(
               &indices, |&i| pl.hand.cards[i], card_db)
       } else { indices };

   Two details matter and both are easy to get wrong:
     - it dedupes the CANDIDATE SET, not the selection, so the duplicate print is
       never OFFERED (the Rust comment says so explicitly: "Deduping the
       CANDIDATE SET (rather than filtering after the selection) also means the
       duplicate is never offered, so the player cannot select it");
     - the key is the card's NORMALIZED NAME at that index, so two PRINTS of one
       character collapse to the first index -- 「名前の異なる」 compares names,
       not card numbers. util.c's rb_dedupe_by_normalized_name takes CARD IDS and
       therefore returns "the first index of every distinct id", which is a
       different answer; the loop below is over INDICES, which is what Rust does.
       The normalizer is rb_card_normalize_name, the already-exported twin of
       `CardDatabase::normalize_name` (core/card.rs:675-685: drop every
       whitespace character), not util.c's file-static rb_norm_ws -- that one only
       drops ASCII whitespace and is a weaker normalizer than Rust's.
   util.c's rb_distinct_should_dedupe is the shared predicate (it is already
   exported) so the three spellings stay in ONE place. */
static int cost_dedupe_indices_by_name(const RbPlayer *P, const int *idx, int n,
                                       int *out, int max) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(uint32_t, seen, RB_MAX_HAND);
    if (!seen) return 0;
#else
    uint32_t seen[RB_MAX_HAND];
#endif
    int  nseen = 0;
    int  m = 0;
    for (int i = 0; i < n && m < max; i++) {
        int k = idx[i];
        int keep = 1;
        if (k >= 0 && k < P->hand.n) {
            Card c;
            if (rb_decode_card_by_index((uint32_t)P->hand.cards[k], &c)) {
                if (c.name) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, nm, 256);
                    if (!nm) { rb_free_card(&c); continue; }
#else
                    char nm[256];
#endif
                    rb_card_normalize_name(c.name, nm, 256);
                    uint32_t h = 2166136261u;
                    for (const unsigned char *p = (const unsigned char *)nm; *p; p++)
                        h = (h ^ (uint32_t)*p) * 16777619u;
                    int dup = 0;
                    for (int s = 0; s < nseen; s++)
                        if (seen[s] == h) { dup = 1; break; }
                    if (dup) keep = 0;
                    else if (nseen < RB_MAX_HAND) seen[nseen++] = h;
                }
                rb_free_card(&c);
            }
            /* util.rs:2185-2187 -- `.unwrap_or(true)`: a card missing from the
             * database is KEPT, not dropped. */
        }
        if (keep) out[m++] = idx[i];
    }
    return m;
}
/* ── energy_count_any() ──
   The Rust decoder folds BOTH wire keys "energy_count" and "energy" onto the
   single field `energy_count` (engine/src/ability/effect_decoder_gen.rs:164
   and :226). The C extras table keeps the raw wire key, so both spellings
   have to be consulted: 桜坂しずく PL!N-pb1-003-R and 園田海未 PL!-bp5-004-R＋
   ship `energy`, and reading only "energy_count" silently paid 0 energy. */
int rb_cost_energy_count_any(const AbilityEffect *e) {
    if (!e) return -1;
    if (rbe_energy_count_has(e)) return rbe_energy_count_int(e);
    if (rbe_energy_has(e)) return rbe_energy_int(e);
    return -1;
}
static int eff_energy_count(const AbilityEffect *e, int dflt) {
    int n = rb_cost_energy_count_any(e);
    return n < 0 ? dflt : n;
}

/* ── action-type predicates ── */
static int cost_is_energy(const AbilityEffect *e) {
    if (!e) return 0;
    if (rb_effect_action_type(e) == RB_ACTION_PAY_ENERGY) return 1;
    const char *t = e->target;
    return t && strstr(t, "energy") != NULL;
}
static int cost_is_change_state(const AbilityEffect *e) {
    if (!e) return 0;
    if (rb_effect_action_type(e) == RB_ACTION_CHANGE_STATE) return 1;
    const char *t = e->target;
    return t && strstr(t, "wait") != NULL;
}
static int cost_is_sequential(const AbilityEffect *e) {
    if (!e || !rb_effect_action_str(e)) return 0;
    int at = rb_effect_action_type(e);
    return at == RB_ACTION_SEQUENTIAL || at == RB_ACTION_SEQUENTIAL_COST;
}
static int cost_is_move_cards(const AbilityEffect *e) {
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_MOVE_CARDS;
}
static int cost_is_energy_condition(const AbilityEffect *e) {
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_ENERGY_CONDITION;
}
static int cost_is_reveal(const AbilityEffect *e) {
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_REVEAL;
}
static int cost_is_place_energy_under_member(const AbilityEffect *e) {
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_PLACE_ENERGY_UNDER_MEMBER;
}
static int cost_is_custom_under_member(const AbilityEffect *e) {
    return e && rb_effect_action_str(e) && rb_effect_action_type(e) == RB_ACTION_CUSTOM &&
           rb_effect_dest_str(e) && strstr(rb_effect_dest_str(e), "under_member") != NULL;
}

/* ── Mirror cost.rs: has_skip_prompt ── */
static int has_skip_prompt(const AbilityEffect *cost) {
    if (!cost) return 0;
    if (cost_is_energy(cost)) {
        return !(rbe_any_number_has(cost) && rbe_any_number_int(cost) == 1);
    }
    if (cost_is_change_state(cost)) {
        return rbe_self_cost_has(cost) && rbe_self_cost_int(cost) == 1;
    }
    return 0;
}

/* ── effect_uses_selected_cards ──
   Mirrors engine/src/ability/cost/handlers.rs:16-27: true when the effect
   reads the selected-cards zone, directly or through its sequential
   children. Determines whether a cost reveal must populate selected_cards. */
static int effect_uses_selected_cards(const AbilityEffect *e) {
    if (!e) return 0;
    if (rb_effect_source_str(e) && !strcmp(rb_effect_source_str(e), "selected_cards")) return 1;
    for (int i = 0; i < e->n_child; i++)
        if (effect_uses_selected_cards(e->child[i])) return 1;
    return 0;
}

/* ── CSV splitter ── */
static int split_csv(const char *s, char out[][64], int max) {
    if (!s || !*s) return 0;
    int n = 0;
    const char *p = s;
    while (*p && n < max) {
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        if (len >= 64) len = 63;
        memcpy(out[n], p, len);
        out[n][len] = '\0';
        n++;
        if (!comma) break;
        p = comma + 1;
    }
    return n;
}

/* ── group / character matchers ── */
static int card_matches_any_group(int card_id, const char *group_csv) {
    if (!group_csv || !*group_csv) return 1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if (!groups) return 0;
#else
    char groups[16][64];
#endif
    int ng = split_csv(group_csv, groups, 16);
    for (int i = 0; i < ng; i++)
        if (rb_card_matches_group_str(card_id, groups[i])) return 1;
    return 0;
}
static int card_matches_any_character(int card_id, const char *chars_csv) {
    if (!chars_csv || !*chars_csv) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, chars, 16, 64);
    if (!chars) return 0;
#else
    char chars[16][64];
#endif
    int nc = split_csv(chars_csv, chars, 16);
    const char *names[16];
    for (int i = 0; i < nc; i++) names[i] = chars[i];
    return rb_card_matches_characters(card_id, names, nc);
}

/* ── group_names: ONE entry, not the whole CSV ─────────────────────────────
 *
 * `card_matches_any_group` above is the twin of Rust's `card_matches_any_group`
 * (util.rs:799) and is correct only where the Rust source spells that call out.
 * The other shape in this file reads `AbilityEffect::group_name()` (core/card.rs
 * :2462 = `group_names.first()`) — ONE name, never the joined list. The C
 * bytecode decoder flattens the Rust `Vec<String>` into a single comma-joined
 * extra, so handing that whole string to `rb_card_matches_group_str` compares
 * "lilywhite,μ's" as one exact token and admits nothing.
 *
 * util.c already carries `rb_group_name_first` / `rb_effect_group_name` /
 * `rb_card_matches_effect_group` for this, but all three are `static` and are
 * NOT declared in include/rabuka.h, so this file carries a local twin rather
 * than editing a file this change does not own. */
static const char *group_name_first(const char *group_names, char *buf, size_t bufsz) {
    if (!group_names || !*group_names) return NULL;
    const char *comma = strchr(group_names, ',');
    size_t len = comma ? (size_t)(comma - group_names) : strlen(group_names);
    if (!buf || bufsz == 0) return group_names;
    if (len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_names, len);
    buf[len] = '\0';
    return buf;
}

/* Pass when the effect names no group, else match `group_names.first()`. */
static int card_matches_group_name_first(int card_id, const char *group_names) {
    char buf[128];
    const char *g = group_name_first(group_names, buf, sizeof buf);
    if (!g || !*g) return 1;
    return rb_card_matches_group_str(card_id, g);
}

/* ══════════════════════════════════════════════════════════════════════════
   Shared display labels — handlers.rs:108-166 needs them and the Rust twins
   are not reachable from C:

     - util::card_plural            (ability/util/labels.rs:9-11)
     - util::card_type_label        (ability/util/labels.rs:24-32)
     - util::card_type_label_ja     (ability/util/labels.rs:34-42)

   look.c:97 and describe.c:1816-1822 each carry a private twin of the first
   two, so neither can be called from here without editing a file this change
   does not own.

   `card_type_label` must be the labels.rs pair, NOT describe.rs's
   `card_type_label_inner` (describe.rs:71-91, exported as
   rb_desc_card_type_label): the two disagree on exactly one input —
   energy_card renders as "energy" in describe.rs:86 and "energy card" in
   labels.rs:29 — and handlers.rs:112 / :146 call the labels.rs one.
   ══════════════════════════════════════════════════════════════════════════ */
static const char *cost_card_plural(int count) {
    return count == 1 ? "card" : "cards";
}
static const char *cost_card_type_label(const char *ct) {
    if (!ct) return "card";
    if (!strcmp(ct, "member_card")) return "member";
    if (!strcmp(ct, "live_card"))   return "live card";
    if (!strcmp(ct, "energy_card")) return "energy card";
    return ct;
}
static const char *cost_card_type_label_ja(const char *ct) {
    if (!ct) return "";
    if (!strcmp(ct, "member_card")) return "メンバー";
    if (!strcmp(ct, "live_card"))   return "ライブカード";
    if (!strcmp(ct, "energy_card")) return "エネルギー";
    return ct;
}

/* The operator's English/Japanese phrase. `op` is the wire spelling of
   `AbilityCost::cost_limit_operator` (core/card.rs:2811-2817: ">=", "<=",
   ">", "<", "=" with "==" as an alias). handlers.rs:128 / :155 default the
   field to Operator::Lte, and Operator is a closed enum there, so an
   unrecognised spelling takes the Lte branch — exactly what `unwrap_or(Lte)`
   does for the absent field. */
static const char *cost_op_word(const char *op, int ja) {
    int is_lte = !op || !*op || !strcmp(op, "<=");
    if (ja)
        return is_lte ? "以下" : !strcmp(op, "<") ? "未満"
             : !strcmp(op, ">=") ? "以上" : !strcmp(op, ">") ? "超" : "ちょうど";
    return is_lte ? "or less" : !strcmp(op, "<") ? "less than"
         : !strcmp(op, ">=") ? "or more" : !strcmp(op, ">") ? "more than"
         : "equal to";
}

/* `Vec<String>::join(sep)` over a comma-joined extras value. */
static void cost_join_csv(char *out, size_t outsz, const char *csv, const char *sep) {
    out[0] = '\0';
    if (!csv || !*csv) return;
    char buf[256];
    strncpy(buf, csv, sizeof(buf) - 1);
    buf[sizeof(buf) - 1] = '\0';
    size_t used = 0;
    char *tok = strtok(buf, ",");
    while (tok) {
        size_t need = strlen(tok) + strlen(sep) + 1;
        if (used + need > outsz) break;
        if (used) { strcpy(out + used, sep); used += strlen(sep); }
        strcpy(out + used, tok);
        used += strlen(tok);
        tok = strtok(NULL, ",");
    }
    out[used] = '\0';
}

/* ── cost_filter_desc_en / cost_filter_desc_ja (handlers.rs:108-166) ─────────
   The one place a move_cards cost's filters are spelled out for the player.
   BOTH spellings were absent from this file: the hand-cost prompt at :817-826
   hard-coded "Select %d card(s) from hand", so a cost filtered to
   「『Liella!』のメンバーカードを1枚」 was announced as a bare card pick, and
   the Japanese prompt this same function also builds was missing entirely.
   Emits "" when the cost carries no filter at all (handlers.rs:138 / :165). */
static void cost_filter_desc(const AbilityEffect *cost, int ja, char *out, size_t outsz) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, parts, 8, 128);
    if (!parts) { if (out && outsz) out[0] = '\0'; return; }
#else
    char parts[8][192];
#endif
    int np = 0;
    const char *ct = cost_card_type_any(cost);
    if (ct && *ct && np < 8) {
        snprintf(parts[np], sizeof parts[0], "%s",
                 ja ? cost_card_type_label_ja(ct) : cost_card_type_label(ct));
        np++;
    }
    const char *groups = rbe_group_names_str(cost);
    if (groups && *groups && np < 8) { cost_join_csv(parts[np], sizeof parts[0], groups, " / "); if (parts[np][0]) np++; }
    const char *chars = rbe_characters_str(cost);
    if (chars && *chars && np < 8) { cost_join_csv(parts[np], sizeof parts[0], chars, " / "); if (parts[np][0]) np++; }
    if (rbe_cost_limit_has(cost) && np < 8) {
        const char *op = rbe_cost_limit_operator_str(cost);
        if (ja) snprintf(parts[np], sizeof parts[0], "コスト%s %d", cost_op_word(op, 1), rbe_cost_limit_int(cost));
        else    snprintf(parts[np], sizeof parts[0], "cost %s %d", cost_op_word(op, 0), rbe_cost_limit_int(cost));
        np++;
    }
    if (np == 0) { out[0] = '\0'; return; }
    /* handlers.rs:138 joins the EN parts with ", " inside " (...)" and :165
       joins the JA parts with the FULLWIDTH comma inside FULLWIDTH
       parentheses. Both separators are spelled as escapes so no multi-byte
       literal can be split by an editor. */
    const char *sep = ja ? "\xE3\x80\x81" : ", ";
    size_t used = 0;
    for (int i = 0; i < np; i++) {
        size_t add = strlen(parts[i]) + strlen(sep) + 1;
        if (used + add > outsz) break;
        if (used) { strcpy(out + used, sep); used += strlen(sep); }
        strcpy(out + used, parts[i]);
        used += strlen(parts[i]);
    }
    out[used] = '\0';
    if (used == 0) return;
    if (ja) {
        char body[120];
        strncpy(body, out, sizeof(body) - 1);
        body[sizeof(body) - 1] = '\0';
        snprintf(out, outsz, "\xEF\xBC\x88%s\xEF\xBC\x89", body);
    } else {
        char body[120];
        strncpy(body, out, sizeof(body) - 1);
        body[sizeof(body) - 1] = '\0';
        snprintf(out, outsz, " (%s)", body);
    }
}

/* ── Mirror cost.rs: get_change_state_candidates ── */

/* The card a `self_cost` leg resolves against.
   Rust compares against `gs.activating_card`, which
   `AbilityResolver::resolve_ability` (resolver.rs:1161) publishes for the whole
   resolution — including the 登場 path, because trigger_debut_abilities
   (turn/triggers.rs:108-127) enqueues the debut ability and the drain calls
   resolve_ability with that card.

   The C never published it on either path: `rb_process_current_ability`
   (game_state_abilities.c) leaves g->activating_card alone, and engine.c's
   inline 登場 loop had no queue entry at all. So `self_cost` compared against
   -1, matched no stage slot, and validate_cost rejected the WHOLE bundled
   「ウェイトにし、手札を1枚控え室に置いてもよい」 cost. Fall back to the
   resolving queue entry's card so the self_cost leg finds the member that is
   actually being placed. `exclude_self` deliberately keeps reading
   g->activating_card only, so nothing else in this file changes behaviour. */
static int cost_self_activating_card(const GameState *g) {
    if (g->activating_card >= 0) return g->activating_card;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        int cid = g->queue.entries[g->queue.cur].card_id;
        if (cid >= 0) return cid;
    }
    return g->cost_tx.deferred_host;
}

static int get_change_state_candidates_for(const GameState *g, int actor,
                                           const char *target,
                                           const char *card_type,
                                           const char *group_names,
                                           int exclude_self,
                                           int self_cost,
                                           int check_name,
                                           const char *state,
                                           int activating_id,
                                           int *out_positions, int max) {
    const RbPlayer *P = &g->p[actor];
    int n = 0;
    for (int i = 0; i < RB_STAGE_SIZE && n < max; i++) {
        int id = P->stage[i];
        if (id == RB_EMPTY_SLOT) continue;
        if (self_cost) {
            if (activating_id != id) continue;
        } else if (exclude_self && activating_id == id) {
            continue;
        }
        if (card_type && *card_type && !rb_card_matches_type(id, card_type)) continue;
        if (group_names && *group_names) {
            if (!card_matches_any_group(id, group_names)) {
                if (!check_name || !card_matches_any_character(id, group_names))
                    continue;
            }
        }
        if (state && *state) {
            const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, id);
            int matches;
            if (!strcmp(state, "active")) {
                matches = !ori || strcmp(ori, "wait") != 0;
            } else if (!strcmp(state, "wait")) {
                matches = ori && !strcmp(ori, "wait");
            } else {
                matches = ori && !strcmp(ori, state);
            }
            if (!matches) continue;
        }
        out_positions[n++] = id;
    }
    return n;
}

/* The DERIVED-activating-card spelling every pay-time call site uses. Rust's
   `get_change_state_candidates` takes the activating card as an argument; at pay
   time that is `gs.activating_card`, which the C has to reconstruct (see
   cost_self_activating_card above). */
static int get_change_state_candidates(const GameState *g, int actor,
                                       const char *target,
                                       const char *card_type,
                                       const char *group_names,
                                       int exclude_self,
                                       int self_cost,
                                       int check_name,
                                       const char *state,
                                       int *out_positions, int max) {
    int activating_id = self_cost ? cost_self_activating_card(g) : g->activating_card;
    return get_change_state_candidates_for(g, actor, target, card_type, group_names,
                                           exclude_self, self_cost, check_name, state,
                                           activating_id, out_positions, max);
}

/* ── player_prefix ── */
static const char *player_prefix(const GameState *g, int card_id) {
    if (!g) return "??";
    for (int pl = 0; pl < 2; pl++)
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            if (g->p[pl].stage[s] == card_id) return pl == 0 ? "P1" : "P2";
    for (int pl = 0; pl < 2; pl++) {
        for (int i = 0; i < g->p[pl].hand.n; i++)
            if (g->p[pl].hand.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
        for (int i = 0; i < g->p[pl].energy.n; i++)
            if (g->p[pl].energy.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
    }
    return "??";
}

/* ── emit_pay_skip_gate ──
   Open the pay-or-skip gate (cost/handlers.rs:1371-1378).

   The answer is routed by RbQueueEntry.cost, the "amount this gate charges
   when it is ACCEPTED" the answer path reads back (choice.c:3442-3443:
   `if (W->energy_active >= e->cost) W->energy_active -= e->cost;`). Nothing in
   the C ever WROTE that field -- `entries[].cost` has zero writers tree-wide,
   so it is always 0 and an accepted pay/skip gate taps nothing:
   `energy_active -= 0`. That is the cost.c half of the "paying an optional
   energy cost changes no energy" symptom, and it is fixed here because this
   function is the only place in the cost path that knows the printed amount
   before the player answers.

   Rust has no equivalent field: the gate writes `pending.card =
   ChoiceCard::Energy`, and `handle_optional_cost_payment` re-derives the amount
   from `gs.entry_cost()` at answer time (handlers.rs:1393/1482-1490). The C's
   `rb_handle_optional_cost_payment` does the same re-derivation, but no live
   path calls it -- only tests/test_parity_cost_compound.c does -- so the C
   needs the number carried on the entry instead.

   Only an energy gate gets a non-zero amount: `e->action` is the gate's own
   cost, and a non-energy gate charges nothing on acceptance, so 0 is right. */
static void emit_pay_skip_gate(GameState *g, int actor, const AbilityEffect *e,
                               const char *description, int optional,
                               const char *route) {
    RbChoiceRoute r = RB_ROUTE_OPTIONAL_COST;
    if (route && !strcmp(route, "ChoiceCost")) r = RB_ROUTE_CHOICE_COST;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, optional,
                   "pay_optional_cost:skip");
    RbChoice *pending = &g->queue.pending;
    if (pending->description[0] == '\0')
        strncpy(pending->description, description, sizeof(pending->description) - 1);
    pending->route = r;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        int amount = (e && rb_effect_action_type(e) == RB_ACTION_PAY_ENERGY)
                         ? eff_energy_count(e, 0) : 0;
        g->queue.entries[g->queue.cur].cost = amount > 0 ? amount : 0;
        g->queue.entries[g->queue.cur].choice_card_no = r;
    }
}

/* ── cost_publish_pending ──
   Publish a prompt this file built by hand.

   pay_cost_move_cards and pay_cost_inner assemble their `pending` with a raw
   memset (they need filter fields the generic emitter has no parameter for:
   cost_limit / cost_limit_op / characters / target_player_id). Building it by
   hand is fine; PUBLISHING it by hand was not. `memset` + `has_pending = 1`
   leaves three of the five things rb_emit_choice does:

     - the Choice.actor of the published prompt is never set, so the answer
       would be attributed to whatever stale seat the previous prompt left,
       not to the player the cost asked;
     - rb_queue_pause_for_choice is never called, so the current entry's
       `choice_player_id` is never filled and queue.state stays RESOLVING.
       The answer therefore arrives with the entry still open, and the drain
       after it re-runs the whole ability from the top: the cost is offered
       again and the prompt re-opens in a loop;
     - the look/resume scratch fields are left at whatever the previous
       prompt left in them, so a stale resume_after_look fires against this
       prompt's answer.

   This is the same contract rb_emit_choice honours (choice.c:4724-4770), in
   the same order: pause FIRST (its first line is
   `if (state == RB_QUEUE_AWAITING_CHOICE) return;`, ability_queue.c:412, so
   stamping first makes it a no-op), stamp the prompt's own Choice.actor, then
   stamp the QueueState. */
static void cost_publish_pending(GameState *g, int actor) {
    if (!g) return;
    rb_resolver_look_reset(g);
    g->queue.pending.actor = actor;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(RbChoice, ch_heap, &g->queue.pending);
        if (ch_heap) {
            ch_heap->actor = actor;
            rb_queue_pause_for_choice(g, ch_heap);
        }
#else
        RbChoice ch = g->queue.pending;
        ch.actor = actor;
        rb_queue_pause_for_choice(g, &ch);
#endif
    }
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
}

/* ── cost_drop_pending_actions ──
    Rust's `entry.pending_actions.clear()` and `entry.pending_actions = vec![alt]`
    (cost/handlers.rs:1417-1420, :1435) both ASSIGN a fresh Vec, dropping whatever
    the entry was holding. rb_queue_take_pending_actions is the same release in
    the C: it detaches the batch AND frees every owned clone in it
    (ability_queue.c:993-998). Unlike writing `pending_actions_n = 0` by hand it
    keeps the ownership contract at ability_queue.c:18-45 — exactly one of the
    three sanctioned release paths runs for a given batch, so no parked clone
    leaks and none is freed twice.

    Only the arms where Rust genuinely REPLACES or CLEARS the batch may call this.
    The arms where Rust EXECUTES it must not; see cost_arm_resume. */
static void cost_drop_pending_actions(GameState *g) {
    if (!g) return;
    rb_queue_take_pending_actions(g);
}

/* ── cost_arm_resume ──
    The epilogue every answer arm of this file ends with. It deliberately does NOT
    consume the parked tail.

    WHY. Rust calls `AbilityResolver::resume_pending_actions` from here
    (cost/handlers.rs:1422 on the skip arm, :1437 on the insufficient-energy arm,
    :1480 and :1656 on the pay arms, :1732 on the all-hand-discard arm), and that
    function is Rust's SINGLE consumer of the parked batch: it takes the batch and
    runs each command through `self.execute_effect`, re-parking the remainder when
    a command opens a new prompt (choice.rs:117-135, and :126-128 ->
    requeue_remaining_after_choice :87-115). Rust therefore has exactly one
    execution point and it is inside this call.

    The C cannot put the execution HERE, because this arm is not the bottom of the
    C's answer path. `rb_handle_optional_cost_payment` and
    `rb_handle_pay_cost_all_discard` are reached from choice.c's pay/skip arm
    (choice.c:3682) and the all-discard arm (choice.c:4820), both of which sit
    inside `rb_resolver_handle_select_target`; that function RETURNS into
    `rb_resume_with_choice_indices_internal`, which then calls
    `rb_resolver_continue_siblings(g, actor, host, cont, cont_from)`
    (choice.c:4927 for the pay/skip arm, :4821 for the all-discard arm — the very
    next line) before the choice_resume tail normalizes the state and drains
    (choice.c:4980-4993).

    `rb_resolver_continue_siblings` (choice.c:4361-4385) is ALREADY a faithful
    port of choice.rs:117-135: it takes the batch by ownership,
    rb_execute_effect_ex's each command in order, rb_queue_repark_pending_actions
    the remainder when a sub-prompt interrupts, and stamps entry.effect_started
    (choice.rs:81-83). It is the C's single execution point, one step further down
    the SAME call chain.

    So the two-sources rule for this file: the C executes the tail at
    rb_resolver_continue_siblings, and a cost arm must LEAVE the batch parked for
    it. The old body here called rb_queue_take_pending_actions — which detaches
    and FREES the batch and returns only the count — and then drained the queue
    that many times having executed nothing. The batch was destroyed at this
    point, so by the time rb_resolver_continue_siblings ran,
    rb_queue_has_pending_actions() was false and it took its `cont` FALLBACK walk
    (choice.c:4386-4397) over the parked parent tree instead of the owned path:
    the same steps ran a second time, from the other of the two carriers. That is
    the defect: the tail was not merely discarded, its destruction is what forced
    the double execution.

    Note the polarity is the OPPOSITE of choice.c's rb_resolver_resume_pending_actions,
    whose two "faithful" execution variants both regressed (choice.c:588-623).
    That site is reached from arms whose C continuation has ALREADY been walked
    before it returns, so executing there double-counts. Here the continuation has
    NOT run yet — it is still parked — so consuming it is precisely what causes the
    double-count. Leaving it parked is the fix; the count-only take that stood here
    was the bug.

    The drain is kept because it is not the batch's business and it preserves this
    arm's behaviour for any caller that reaches it without a current entry (the
    direct test callers, tests/test_parity_cost_compound.c:380/:389, where
    rb_drain_ability_queue is a no-op). The live callers get their drain from the
    choice_resume tail either way. */
static int cost_arm_resume(GameState *g) {
    if (!g) return -1;
    rb_drain_ability_queue(g);
    return 0;
}

/* ── execute_move_cards (simple zone transfer for cost payment) ── */
/* Rule 4.12: the "waitroom"/"discard" destination below is 控え室, the public
   zone for used cards (4.12.1); its card order is not managed (4.12.2). */
static int execute_move_cards(GameState *g, int actor, const AbilityEffect *cost) {
    const char *src = rb_effect_source_str(cost) ? rb_effect_source_str(cost) : "";
    const char *dst = rb_effect_dest_str(cost) ? rb_effect_dest_str(cost) : "discard";
    int count = cost->count > 0 ? cost->count : 1;
    int moved = 0;
    int moved_ids[RB_MAX_ZONE];
    RbPlayer *P = &g->p[actor];

    if (!strcmp(src, "stage")) {
        /* handlers.rs:192-196 passes the activating card EXPLICITLY for
           self_cost filters; move/mod.rs:1021-1042's is_self_cost arm then pays
           THIS member (recycling its under-cards), not the first stage slot.
           The old loop walked slot order, so activating the second member's
           起動 paid the first member instead -- measured: PL!S-bp6-008-R removed
           the PL!N-PR-033-PR watcher standing left of it, so the watcher's
           appearance draw never fired. */
        int self_cost = eff_bool(cost, "self_cost", 0);
        extern int rb_player_remove_member_from_stage_with_recycling(GameState *g, int pl, int index);
        for (int i = 0; i < RB_STAGE_SIZE && moved < count; i++) {
            if (P->stage[i] != RB_EMPTY_SLOT) {
                if (self_cost) {
                    int act = cost_self_activating_card(g);
                    if (act < 0 || P->stage[i] != act) continue;
                }
                int cid;
                if (self_cost) {
                    cid = rb_player_remove_member_from_stage_with_recycling(g, actor, i);
                    if (cid < 0) continue;
                } else {
                    cid = P->stage[i];
                    P->stage[i] = RB_EMPTY_SLOT;
                    P->stage_wait[i] = 0;
                }
                /* move/transport.rs:43-53 remove_card_from_any_zone records
                   last_vacated_stage_area for EVERY stage removal, cost
                   included: a following `same_area` placement consumes it
                   (move/mod.rs:625-650). Without this the B1 cost vacated
                   nothing and the retrieved card landed in the first free slot
                   (parity_wave1c B1/B3). */
                g->baton_last_vacated_area[actor] = i;
                if (!strcmp(dst, "waitroom") || !strcmp(dst, "discard")) {
                    if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = cid;
                } else if (!strcmp(dst, "energy")) {
                    if (P->energy.n < RB_MAX_ZONE) P->energy.cards[P->energy.n++] = cid;
                } else if (!strcmp(dst, "hand")) {
                    if (P->hand.n < RB_MAX_HAND) P->hand.cards[P->hand.n++] = cid;
                } else if (!strcmp(dst, "energy_deck")) {
                    if (P->energy_deck.n < RB_MAX_ZONE) P->energy_deck.cards[P->energy_deck.n++] = cid;
                } else if (!strcmp(dst, "deck_bottom") || !strcmp(dst, "deck")) {
                    /* C main deck is top-index-0 (see move.c resolve_from_deck),
                       so the BOTTOM is the append end. */
                    if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = cid;
                } else if (!strcmp(dst, "deck_top")) {
                    if (P->deck.n < RB_MAX_ZONE) {
                        for (int k = P->deck.n; k > 0; k--) P->deck.cards[k] = P->deck.cards[k - 1];
                        P->deck.cards[0] = cid;
                        P->deck.n++;
                    }
                }
                if (moved < RB_MAX_ZONE) moved_ids[moved] = cid;
                moved++;
            }
        }
        g->mods.last_cost_discard_count = moved;
    } else {
        RbBag *src_bag = NULL;
        if (!strcmp(src, "hand")) src_bag = &P->hand;
        else if (!strcmp(src, "deck") || !strcmp(src, "deck_top")) src_bag = &P->deck;
        else if (!strcmp(src, "waitroom") || !strcmp(src, "discard")) src_bag = &P->discard;
        else if (!strcmp(src, "energy") || !strcmp(src, "energy_zone")) src_bag = &P->energy;

        if (src_bag) {
            /* 「このカードを控え室からデッキの一番下に置く」 -- a self-cost whose
               SOURCE is the waitroom. Rust move/source.rs:1174-1190 resolves it
               against activating_card_id with NO selection prompt; the C had the
               same arm for `stage` only (above), so this leg popped the LAST
               card of the bag (whatever it was) instead of the activating card.
               Measured: PL!-bp8-006-P moved an unrelated member to the deck
               bottom and left Maki in the waitroom (Rust twin
               bp08_sections/maki_test.rs:48-70 expects Maki at the bottom).
               Swapping the activating card to the bag end lets the generic
               loop below place it with the shared destination ladder. */
            if (eff_bool(cost, "self_cost", 0)) {
                int act = cost_self_activating_card(g);
                int pos = -1;
                for (int i = 0; i < src_bag->n; i++)
                    if (src_bag->cards[i] == act) { pos = i; break; }
                if (pos >= 0 && pos != src_bag->n - 1) {
                    int t = src_bag->cards[pos];
                    src_bag->cards[pos] = src_bag->cards[src_bag->n - 1];
                    src_bag->cards[src_bag->n - 1] = t;
                }
            }
            /* move/mod.rs:734-743 + :259-356 — the DIRECT-TAKE path calls
               maybe_prompt_deck_order with DeckOrderHint::of(effect) BEFORE
               moving the taken cards. A fixed-count discard->deck_bottom cost
               with placement_order=any_order (PL!N-bp3-009-R＋, where the
               waitroom holds exactly `count` eligible cards and no selection
               prompt is opened) parks a SelectTarget{target:"order"} prompt
               instead of dropping the cards in bag order. Rust's
               `util::zone_remove_at_indices` sorts the exact indices descending
               before `remove_at` (selection.rs:136-142), so `taken` (and thus
               `maybe_prompt_deck_order`'s `order_pool`) is reverse bag order.
               C's loop below also pops from the end, so build the prompt pool
               from the tail in descending index order. */
            {
                const char *po = rbe_placement_order_str(cost);
                int any_num = eff_bool(cost, "any_number", 0);
                int deck_dst = !strcmp(dst, "deck") || !strcmp(dst, "deck_top") ||
                               !strcmp(dst, "deck_bottom");
                int discard_src = !strcmp(src, "discard") || !strcmp(src, "waitroom");
                if (po && !strcmp(po, "any_order") && !any_num && deck_dst &&
                    discard_src && count > 1 && src_bag->n >= count) {
                    int taken[RB_MAX_ZONE];
                    int n_taken = 0;
                    for (int i = src_bag->n - 1;
                         i >= src_bag->n - count && n_taken < RB_MAX_ZONE; i--)
                        taken[n_taken++] = src_bag->cards[i];
                    AbilityEffect view;
                    memset(&view, 0, sizeof(view));
                    rb_effect_set_source_str(&view, "discard");
                    rb_effect_set_dest_str(&view, dst);
                    rb_effect_append_extra_borrowed(&view, "placement_order", "any_order");
                    extern int rb_move_maybe_prompt_deck_order(GameState *g, int actor,
                                                               const AbilityEffect *e,
                                                               const int *taken,
                                                               int n_taken);
                    if (rb_move_maybe_prompt_deck_order(g, actor, &view, taken, n_taken)) {
                        /* Rust took the cards out of the source before the
                           prompt; the answer places them on the deck. */
                        src_bag->n -= count;
                        return 0;
                    }
                }
            }
            while (moved < count && src_bag->n > 0) {
                int cid;
                if (src_bag == &P->deck) {
                    /* The C main deck is TOP-INDEX-0 (see the deck_top
                       DESTINATION arm below), so popping the bag's END mills the
                       BOTTOM card. Rust resolves a deck source with
                       main_deck.draw() = cards.remove(0) (core/zones.rs:1196-1205). */
                    cid = src_bag->cards[0];
                    for (int k = 0; k + 1 < src_bag->n; k++)
                        src_bag->cards[k] = src_bag->cards[k + 1];
                    src_bag->n--;
                } else if (src_bag == &P->energy) {
                    /* EnergyZone::pop_back (zones.rs:992-999): the active
                       count drops when the popped card sat in the active
                       prefix. A raw `--energy.n` left energy_active stale,
                       so after paying 「エネルギー置き場のN枚をエネルギー
                       デッキに置く」 the E dump stayed at the pre-payment
                       count (sp_bp7_007: expected E 1 2, got 4). */
                    cid = rb_energy_pop_back(P);
                    if (cid < 0) break;
                } else {
                    cid = src_bag->cards[--src_bag->n];
                }
                if (!strcmp(dst, "waitroom") || !strcmp(dst, "discard")) {
                    if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = cid;
                } else if (!strcmp(dst, "energy")) {
                    if (P->energy.n < RB_MAX_ZONE) P->energy.cards[P->energy.n++] = cid;
                } else if (!strcmp(dst, "hand")) {
                    if (P->hand.n < RB_MAX_HAND) P->hand.cards[P->hand.n++] = cid;
                } else if (!strcmp(dst, "energy_deck")) {
                    if (P->energy_deck.n < RB_MAX_ZONE) P->energy_deck.cards[P->energy_deck.n++] = cid;
                } else if (!strcmp(dst, "deck_bottom") || !strcmp(dst, "deck")) {
                    if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = cid;
                } else if (!strcmp(dst, "deck_top")) {
                    if (P->deck.n < RB_MAX_ZONE) {
                        for (int k = P->deck.n; k > 0; k--) P->deck.cards[k] = P->deck.cards[k - 1];
                        P->deck.cards[0] = cid;
                        P->deck.n++;
                    }
                }
                if (moved < RB_MAX_ZONE) moved_ids[moved] = cid;
                moved++;
            }
            g->mods.last_cost_discard_count = moved;
        }
    }
    if (moved > 0) {
        /* Record the cost movement (Rust preceding_moved reads it) and arm
           movement watchers (ren ab#1). This cost-local transfer recorded
           neither, so mills paid as costs never fired their watchers. */
        for (int i = 0; i < moved && i < RB_MAX_ZONE; i++)
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                g->recently_moved[g->n_recently_moved++] = moved_ids[i];
        /* Rust finalize assignment `self.selection.moved_cards = moved_ids`:
           write the ONE per-resolution owner (the conditional recovery after
           a cost mill reads source=those_cards from it). */
        rb_resolver_moved_assign(g, moved_ids, moved);
        rb_trigger_auto_abilities_for_movement(g, actor);
    }
    return moved;
}

/* ── execute_place_energy_under_member_non_optional ── */
int execute_place_energy_under_member_non_optional(GameState *g, int actor, const AbilityEffect *e) {
    return rb_effect_place_energy_under_member_non_optional(g, actor, e);
}

/* ── cost_zone_cards ──
   Mirror util::count_in_zone's zone coverage. Returns the card array for the
   source zones this file's validators care about, or NULL for every other zone.

   Rust handlers.rs:377-414 now VALIDATES
   Hand|Stage|Waitroom|Discard|Energy|EnergyZone|Deck|DeckTop|DeckBottom and
   counts a DECK source against deck + waitroom (the refresh pool). An earlier
   version of this table followed handlers.rs:209-214, which no longer describes
   the code, and left the three deck spellings out -- so a 30-card mill from an
   empty deck validated as PAYABLE and fizzled instead of being refused.

   "energy_zone" was MISSING here and its absence was a refusal, not a pass:
   ability/enums.rs:98 spells the alias `"energy" | "energy_zone" => Energy`, and
   six corpus costs carry the wire form — PL!SP-bp5-111-P＋, PL!SP-bp7-007-P,
   PL!SP-bp7-010-P, PL!SP-bp7-022-N, PL!SP-bp7-026-L, PL!SP-bp7-027-L — so
   `Zone::from_str` resolved them to Zone::Energy on the Rust side while every
   C zone read here fell through to "not a cost zone" and cost 0
   (`matching_count = 0 < count`). */
static int cost_count_matching(const RbCardFilter *f, const int16_t *cards, int n) {
    int c = 0;
    for (int i = 0; i < n; i++) {
        int v = cards[i];
        if (rb_count_matching_filter(f, &v, 1)) c++;
    }
    return c;
}
static const int16_t *cost_zone_cards(const RbPlayer *P, const char *src, int *n) {
    *n = 0;
    if (!src || !*src) return NULL;
    if (!strcmp(src, "hand"))          { *n = P->hand.n;          return P->hand.cards; }
    if (!strcmp(src, "waitroom") ||
        !strcmp(src, "discard"))       { *n = P->discard.n;       return P->discard.cards; }
    if (!strcmp(src, "energy") ||
        !strcmp(src, "energy_zone"))   { *n = P->energy.n;        return P->energy.cards; }
    if (!strcmp(src, "deck") ||
        !strcmp(src, "deck_top") ||
        !strcmp(src, "deck_bottom"))   { *n = P->deck.n;          return P->deck.cards; }
    if (!strcmp(src, "stage")) {
        static int16_t stage_ids[RB_STAGE_SIZE];
        int k = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) stage_ids[k++] = P->stage[i];
        *n = k;
        return stage_ids;
    }
    return NULL;
}

/* ── validate_cost ──
   Rust handlers.rs:169-181: SequentialCost recurses into every sub-cost, and
   everything else goes to the leaf check. The leaf body is factored out below
   as validate_leaf_cost_for so validate_mandatory_cost (handlers.rs:192-271,
   281-309) can share it — the two differ ONLY in the activating card they pass
   and in the sub-costs they accept. */
/* handlers.rs:93-108 resolve_cost_player -- the owner of `activating_card`
   wins over the ambient master, because OFFER generation runs before
   gs.activating_card is updated ("gs.activating_card may still hold the
   previous turn's player1 card during player2's Main phase"). The C resolved
   "self" through rb_resolve_target_player, whose master seat comes from a
   stale queue entry: measured soak seed 1353449473 decks=1/2 first=1, where
   P1's own 3021 cost validated against P2's hand at offer time (tpl=1) and
   P1's at pay time (tpl=0), so the AI was offered an activation it could not
   pay. Falls back to the ambient resolution when the card is not located. */
/* Rule 9.4.2.1: a cost can be paid only with that player's resources, which
   is why the seat below comes from the activating card's owner. */
static int cost_resolve_player_seat(const GameState *g, const char *target,
                                    int activating_card, int actor) {
    if (!target || !*target) target = "self";
    if (activating_card >= 0) {
        int seat = rb_owner_of_card(g, activating_card);
        if (seat >= 0) {
            if (!strcmp(target, "self")) return seat;
            if (!strcmp(target, "opponent")) return seat ^ 1;
        }
    }
    int tp = rb_resolve_target_player(g, target);
    return tp >= 0 ? tp : actor;
}

static int validate_leaf_cost_for(const GameState *g, int actor,
                                  const AbilityEffect *cost,
                                  int activating_card) {
    if (rb_effect_action_type(cost) == RB_ACTION_CHOICE_CONDITION) return 1;
    if (cost_is_reveal(cost)) {
        /* handlers.rs:477-510: only a MANDATORY fixed-count hand reveal can be
           refused up front. Optional / max / any_number / count-less / self
           reveals resolve at pay time (auto-decline or count-0 choice). */
        int optional = cost->is_optional || eff_bool(cost, "optional", 0);
        int is_max = eff_bool(cost, "max", 0);
        int any_number = eff_bool(cost, "any_number", 0);
        int self_cost = eff_bool(cost, "self_cost", 0);
        const char *source = rb_effect_source_str(cost);
        if (optional || is_max || any_number || self_cost || cost->count < 0 ||
            !source || strcmp(source, "hand") != 0)
            return 1;
        int aid = (activating_card == RB_ACTIVATING_DERIVED)
                      ? cost_self_activating_card(g) : activating_card;
        const char *target = cost->target ? cost->target : "self";
        int tpl = cost_resolve_player_seat(g, target, aid, actor);
        const RbPlayer *P = &g->p[tpl];
        const char *card_type = cost_card_type_any(cost);
        const char *group_names = rbe_group_names_str(cost);
        int vals[16];
        int nvals = cost_values_any(cost, vals, 16);
        int available = 0;
        for (int i = 0; i < P->hand.n; i++) {
            int cid = P->hand.cards[i];
            if (card_type && *card_type && !rb_card_matches_type(cid, card_type)) continue;
            if (nvals > 0) {
                Card c;
                if (!rb_decode_card_by_index((uint32_t)cid, &c)) continue;
                int face = c.cost ? (int)c.cost : rb_card_get_score(&c);
                rb_free_card(&c);
                int found = 0;
                for (int v = 0; v < nvals; v++) if (face == vals[v]) { found = 1; break; }
                if (!found) continue;
            }
            if (group_names && *group_names && !card_matches_any_group(cid, group_names))
                continue;
            available++;
        }
        if (available < cost->count) return 0;
        return 1;
    }
    if (cost_is_move_cards(cost)) {
        const char *src = rb_effect_source_str(cost) ? rb_effect_source_str(cost) : "";
        int count = cost->count > 0 ? cost->count : 1;
        const char *target = cost->target ? cost->target : "self";
        int tpl = cost_resolve_player_seat(g, target, activating_card, actor);
        int n_cards = 0;
        const int16_t *cards = cost_zone_cards(&g->p[tpl], src, &n_cards);
        /* Unknown / unvalidated source zone: Rust returns Ok(()) immediately. */
        if (!cards) return 1;
        /* Filter-aware: 「『Liella!』のカードを1枚」 is unpayable when the hand
           holds cards but none match the cost filter (handlers.rs:215-222). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return 0;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        rb_effect_filter_subset(cost, &f);
        int available = cost_count_matching(&f, cards, n_cards);
        /* handlers.rs:404-414 -- a deck-sourced mill draws on the REFRESH pool:
           when the deck runs out mid-mill the waitroom shuffles back in, so the
           waitroom's matching cards count as available too (idx 176 Hazuki:
           mill-3 with deck+waitroom both empty was accepted and fizzled
           instead of being refused). */
        if (!strcmp(src, "deck") || !strcmp(src, "deck_top") ||
            !strcmp(src, "deck_bottom")) {
            int nw = 0;
            const int16_t *w = cost_zone_cards(&g->p[tpl], "waitroom", &nw);
            if (w && nw > 0) available += cost_count_matching(&f, w, nw);
        }
        if (rb_debug_enabled("RB_MOVE_DEBUG")) {
            fprintf(stderr, "[COST_LEAF] actor=%d target='%s' tpl=%d act_card=%d src='%s' count=%d n_cards=%d available=%d chars='%s'",
                    actor, target, tpl, activating_card, src, count, n_cards, available,
                    rbe_characters_str(cost) ? rbe_characters_str(cost) : "-");
            for (int ci = 0; ci < n_cards; ci++)
                fprintf(stderr, " %d:%d", cards[ci],
                        cost_count_matching(&f, &cards[ci], 1));
            fprintf(stderr, "\n");
        }
        /* Rule 9.4.2.3 / Q56: costs must be paid in full. */
        if (available < count) return 0;
        return 1;
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    }
    if (cost_is_energy_condition(cost)) {
        int count = cost->count > 0 ? cost->count : 1;
        /* Rust handlers.rs:232-237 resolves the energy condition against
           "self" explicitly, not against the ability's target. */
        int tp = rb_resolve_target_player(g, "self");
        int tpl = (tp >= 0) ? tp : 0;
        const RbPlayer *P = &g->p[tpl];
        if ((int)P->energy.n < count) return 0;
        return 1;
    }
    if (cost_is_change_state(cost)) {
        const char *sc = rbe_state_change_str(cost);
        if (sc && !strcmp(sc, "wait")) {
            const char *target = cost->target ? cost->target : "self";
            int exclude_self = eff_bool(cost, "exclude_self", 0);
            const char *card_type = cost_card_type_any(cost);
            const char *group_names = rbe_group_names_str(cost);
            int self_cost = eff_bool(cost, "self_cost", 0);
            int pos[RB_STAGE_SIZE];
            /* handlers.rs:65/207 -- get_change_state_candidates resolves
               `cost.target` through the same resolve_cost_player (owner of
               activating_card first). The C read the CALLER's seat, so a
               「(::Petite:: Homework を1人ウェイトにし)」-shaped cost filtered
               the wrong player's stage here. */
            int ctpl = cost_resolve_player_seat(g, target, activating_card, actor);
            /* handlers.rs:185-187 — the pay-time spelling passes
               `gs.activating_card`; the offer/activation spelling passes the
               card under consideration, because `gs.activating_card` is not set
               yet when the offer is generated. */
            int aid = (activating_card == RB_ACTIVATING_DERIVED)
                          ? cost_self_activating_card(g) : activating_card;
            int n = get_change_state_candidates_for(g, ctpl, target, card_type,
                                                    group_names, exclude_self,
                                                    self_cost, 0, "active", aid,
                                                    pos, RB_STAGE_SIZE);
            /* Q137 (handlers.rs:451/472): "put to wait" means active -> wait;
               an already-waited member is not a candidate, and no candidate
               means the cost cannot be paid. */
            if (n == 0) return 0;
        }
        return 1;
    }
    if (cost_is_place_energy_under_member(cost)) {
        int count = cost->count >= 0 ? cost->count : 1;
        const char *target = cost->target ? cost->target : "self";
        int aid = (activating_card == RB_ACTIVATING_DERIVED)
                      ? cost_self_activating_card(g) : activating_card;
        int tpl = cost_resolve_player_seat(g, target, aid, actor);
        if ((int)g->p[tpl].energy.n < count) return 0;
        return 1;
    }
    return 1;
}

/* Rule 9.4.2.3: a cost that cannot be paid in full is not paid at all, so
   one unpayable sub-cost refuses the whole cost. */
static int validate_cost(const GameState *g, int actor, const AbilityEffect *cost) {
    if (!cost) return 1;
    if (cost_is_sequential(cost)) {
        for (int i = 0; i < cost->n_child; i++)
            if (!validate_cost(g, actor, cost->child[i])) return 0;
        return 1;
    }
    return validate_leaf_cost_for(g, actor, cost, RB_ACTIVATING_DERIVED);
}

/* ── validate_mandatory_cost (handlers.rs:281-309) ────────────────────────────
   The UPFRONT payability gate for offer generation and activation. It had NO C
   counterpart: game_setup.c:1199 calls rb_validate_cost, which is the PAY-TIME
   twin (handlers.rs:169) and is strictly stronger — it walks optional and
   any-number sub-costs too, so a 「…してもよい」 cost whose optional leg is
   currently unaffordable withheld the whole ability from the offer list.

   Three rules separate the two, and each is a live difference:

     - handlers.rs:287-292 — a whole optional / any-number / max cost resolves
       to pay-zero-or-skip, so it is NEVER a refusal;
     - handlers.rs:294-302 — SequentialCost recurses, ChoiceCondition passes
       (options are chosen at pay time), and PayEnergy is owned by the energy
       gates (check_mandatory_activation_cost + the offer-site energy filter);
     - handlers.rs:192-196 — the activating card is passed EXPLICITLY, because
       `gs.activating_card` is not set when the offer is generated. It is what
       self_cost / exclude_self filter against.

   Live Rust call sites, all of which want this and not rb_validate_cost:
     engine/src/game/game_setup.rs:2188  (stage 起動 offer)
     engine/src/game/game_setup.rs:2295  (discard 起動 offer)
     engine/src/turn/actions/mod.rs:559   (activate_ability, before the card
                                          leaves hand) */
/* ── choice_cost_branch_payable (handlers.rs:568-649, D40) ──────────────────
   Whether one branch of a `choice_condition` cost can actually be paid now.
   Shared by validation (refuse when NO branch is payable, Rule 9.4.2.3) and
   prompt creation (offer only payable branches). Unknown shapes default to
   payable, matching Rust's conservative fallback. */
static int choice_cost_branch_payable(const GameState *g,
                                      const AbilityEffect *branch,
                                      int activating_card, int self_pre_waited) {
    if (!g || !branch) return 1;
    const char *a = rb_effect_action_str(branch);
    if (a && !strcmp(a, "change_state")) {
        const char *sc = rbe_state_change_str(branch);
        if (sc && !strcmp(sc, "wait")) {
            if (eff_bool(branch, "self_cost", 0)) {
                if (activating_card < 0 || activating_card >= RB_MAX_CARD_IDS) return 0;
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, activating_card);
                return !(ori && !strcmp(ori, "wait"));
            }
            const char *target = branch->target ? branch->target : "self";
            int ctpl = cost_resolve_player_seat(g, target, activating_card, -1);
            int exclude_self = eff_bool(branch, "exclude_self", 0) || self_pre_waited;
            int pos[RB_STAGE_SIZE];
            int n = get_change_state_candidates_for(
                g, ctpl, target, cost_card_type_any(branch), rbe_group_names_str(branch),
                exclude_self, 0, 1, "active", activating_card, pos, RB_STAGE_SIZE);
            int is_exact = !eff_bool(branch, "max", 0) && !eff_bool(branch, "any_number", 0);
            int count = branch->count > 0 ? branch->count : 1;
            return is_exact ? (n >= count) : (n > 0);
        }
        return 1;
    }
    if (a && !strcmp(a, "move_cards")) {
        const char *src = rb_effect_source_str(branch) ? rb_effect_source_str(branch) : "";
        if (strcmp(src, "hand")) return 1;
        int count = branch->count > 0 ? branch->count : 1;
        const char *target = branch->target ? branch->target : "self";
        int tpl = cost_resolve_player_seat(g, target, activating_card, -1);
        int n_cards = 0;
        const int16_t *cards = cost_zone_cards(&g->p[tpl], "hand", &n_cards);
        return cards && n_cards >= count;
    }
    if (a && !strcmp(a, "pay_energy")) {
        int energy = eff_energy_count(branch, 0);
        if (energy < 0) energy = 0;
        const char *target = branch->target ? branch->target : "self";
        int tpl = cost_resolve_player_seat(g, target, activating_card, -1);
        return rb_energy_active_count(&g->p[tpl]) >= energy;
    }
    return 1;
}

/* Rule 9.4.2.3 / Q56: a mandatory cost that cannot be paid in full refuses
   the activation outright instead of fizzling after a partial payment.
   `self_pre_waited` mirrors handlers.rs:672-704: an earlier leg of an enclosing
   sequential cost that waits the activating member removes it from the
   candidate pool of a later group-wait choice branch (PL!-pb2-012-P＋). */
static int validate_mandatory_cost_inner(const GameState *g, int actor,
                                         const AbilityEffect *cost,
                                         int activating_card, int self_pre_waited) {
    if (!cost) return 1;
    if (cost->is_optional || eff_bool(cost, "any_number", 0) ||
        eff_bool(cost, "max", 0))
        return 1;
    if (cost_is_sequential(cost)) {
        int pre_waited = self_pre_waited;
        for (int i = 0; i < cost->n_child; i++) {
            const AbilityEffect *sub = cost->child[i];
            if (!validate_mandatory_cost_inner(g, actor, sub, activating_card,
                                               pre_waited))
                return 0;
            if (sub && rb_effect_action_str(sub) && rb_effect_action_type(sub) == RB_ACTION_CHANGE_STATE) {
                const char *sc = rbe_state_change_str(sub);
                if (sc && !strcmp(sc, "wait") && eff_bool(sub, "self_cost", 0))
                    pre_waited = 1;
            }
        }
        return 1;
    }
    if (rb_effect_action_type(cost) == RB_ACTION_CHOICE_CONDITION) {
        if (cost->n_child <= 0) return 1;
        for (int i = 0; i < cost->n_child; i++)
            if (choice_cost_branch_payable(g, cost->child[i], activating_card,
                                           self_pre_waited))
                return 1;
        return 0;
    }
    if (cost_is_energy(cost)) return 1;
    return validate_leaf_cost_for(g, actor, cost, activating_card);
}

static int validate_mandatory_cost(const GameState *g, int actor,
                                   const AbilityEffect *cost,
                                   int activating_card) {
    return validate_mandatory_cost_inner(g, actor, cost, activating_card, 0);
}

/* handlers.rs `check_mandatory_activation_cost` -- the ENERGY gate that
   validate_mandatory_cost deliberately leaves out (its PayEnergy arm returns 1
   because "energy stays owned by check_mandatory_activation_cost"). The C had
   no counterpart at all, so an activation whose {E} cost could not be paid was
   still accepted and paid zero: measured parity_under_member
   margarete_bp4_010_r_no_energy_refused_without_waiting_self (activation
   accepted with 0 energy, energy deck still consumed).
   Walks the cost tree exactly like validate_mandatory_cost: optional /
   any-number / max legs resolve to pay-zero-or-skip and never refuse. */
/* Rule 5.9: paying {E} waits that many ACTIVE energy cards, so affordability
   is an active-count check; Rule 9.4.2.3: an energy cost that cannot be paid
   in full refuses the activation. */
int rb_check_mandatory_activation_cost(const GameState *g, int actor,
                                       const AbilityEffect *cost) {
    if (!g || !cost) return 1;
    if (cost->is_optional || eff_bool(cost, "any_number", 0) ||
        eff_bool(cost, "max", 0))
        return 1;
    if (cost_is_sequential(cost)) {
        for (int i = 0; i < cost->n_child; i++)
            if (!rb_check_mandatory_activation_cost(g, actor, cost->child[i]))
                return 0;
        return 1;
    }
    if (cost_is_energy(cost)) {
        int need = eff_energy_count(cost, 0);
        if (need <= 0) need = cost->count > 0 ? cost->count : 1;
        /* resolver.rs:1693-1708 -- adjusted_cost_after_modify materialises
           cost_reduction_per_group before the gate sees the amount, so
           affordability must price the REDUCED cost (card/effect.rs:1467-1474
           effective_energy_cost_total). Without this a 1-group 海未 activation
           costing 3 was refused at 3 energy. */
        /* Q228 (resolver.rs:1694): the per-group energy reduction is part of
           the activation cost, so affordability is judged on the reduced
           amount. */
        if (cost->cost_reduction_per_group > 0) {
            int groups = rb_distinct_stage_groups(g, actor);
            int reduced = rb_effective_activation_cost_for(g, actor, cost, groups);
            need = reduced;
        }
        int tp = rb_resolve_target_player(g, cost->target ? cost->target : "self");
        if (tp < 0 || tp > 1) tp = (actor >= 0 && actor <= 1) ? actor : 0;
        return rb_energy_active_count(&g->p[tp]) >= need;
    }
    return 1;
}

/* ── offer_same_unit_cost (handlers.rs:648-711) ──────────────────────────────
   「手札の同じユニット名を持つカード2枚を控え室に置いてもよい」 — the optional
   same-unit hand cost. It was MISSING from this file, and its absence was not
   inert: pay_cost_move_cards computed `is_from_hand = hand && !same_unit`, so
   a same-unit cost skipped the hand-selection offer entirely, fell through to
   the raw zone count, and `execute_move_cards` then discarded `count`
   ARBITRARY hand cards with no unit check and no prompt. The two corpus cards
   that carry the flag — PL!HS-PR-016-PR (日野下花帆) and PL!HS-PR-017-PR
   (村野さやか), both ライブ開始時, abilities.json:28171-28180 / :28223-28232 —
   therefore paid themselves from the top of hand whatever it held.

   Rust instead offers ONE card, filtered to units that have at least `count`
   matching members in hand, so the second discard (paid by the shared-gate
   re-entry at handlers.rs:1582) is guaranteed to come from the same unit.
   Returns 1 handled, 0 refused. */
static int offer_same_unit_cost(GameState *g, int actor, const AbilityEffect *cost,
                                int count, int optional, int is_activation) {
    const char *target = cost->target ? cost->target : "self";
    int tp = rb_resolve_target_player(g, target);
    int tpl = (tp >= 0) ? tp : actor;
    const RbPlayer *P = &g->p[tpl];
    const char *card_type = cost_card_type_any(cost);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    rb_effect_filter_subset(cost, &filter);
    /* handlers.rs:662 `filter.card_type = card_type_owned.as_deref()` —
       the cost's own card_type REPLACES the one filter_subset derived. */
    filter.card_type[0] = '\0';
    if (card_type && *card_type)
        strncpy(filter.card_type, card_type, sizeof(filter.card_type) - 1);

    /* Group the eligible hand cards by unit name. handlers.rs:664-673 keys the
       map on `card.unit.clone().unwrap_or_default()`, so a card with NO unit
       groups under "" — and the eligible test at :679-681 reads the same ""
       for it, so a hand of unit-less members is eligible exactly as Rust has
       it. rb_card_unit_name is the canonical accessor (core/data.c:364-371):
       `Card.unit_idx` + rb_card_string cannot tell "absent" from index 0xFFFF. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, unit_names, 24, 40);
    RB_TIGHT_HEAP_ARRAY(uint8_t, unit_counts, 24);
    if (!unit_names || !unit_counts) return 0;
#else
    char    unit_names[24][40];
    uint8_t unit_counts[24];
#endif
    int n_units = 0;
    for (int i = 0; i < P->hand.n; i++) {
        int cid = P->hand.cards[i];
        if (!rb_count_matching_filter(&filter, &cid, 1)) continue;
        const char *u = rb_card_unit_name(cid);
        int found = -1;
        for (int k = 0; k < n_units; k++)
            if (!strcmp(unit_names[k], u)) { found = k; break; }
        if (found < 0) {
            if (n_units >= 24) continue;
            found = n_units++;
            strncpy(unit_names[found], u ? u : "", sizeof(unit_names[0]) - 1);
            unit_names[found][sizeof(unit_names[0]) - 1] = '\0';
            unit_counts[found] = 0;
        }
        unit_counts[found]++;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, eligible, RB_MAX_ZONE);
    if (!eligible) return 0;
#else
    int eligible[RB_MAX_ZONE];
#endif
    int n_eligible = 0;
    for (int i = 0; i < P->hand.n && n_eligible < RB_MAX_ZONE; i++) {
        int cid = P->hand.cards[i];
        const char *u = rb_card_unit_name(cid);
        for (int k = 0; k < n_units; k++)
            if (!strcmp(unit_names[k], u) && unit_counts[k] >= count) {
                eligible[n_eligible++] = i;
                break;
            }
    }
    if (n_eligible == 0) {
        /* handlers.rs:688-696 — an optional, non-activation cost with no
           eligible unit simply returns (the colon gate then suppresses the
           effect); anything else is a refusal. */
        if (optional && !is_activation) return 1;
        return 0;
    }
    int is_optional = optional && !is_activation;
    RbChoice *pending = &g->queue.pending;
    memset(pending, 0, sizeof(*pending));
    pending->kind = RB_CHOICE_SELECT_CARD;
    strncpy(pending->zone, "hand", sizeof(pending->zone) - 1);
    pending->count = 1;
    pending->allow_skip = is_optional;
    pending->route = RB_ROUTE_SELECT_CARDS;
    snprintf(pending->description, sizeof(pending->description),
             "Select 1 card (need %d with the same unit name)", count);
    snprintf(pending->description_ja, sizeof(pending->description_ja),
             "同名ユニットが%d枚必要なカードを1枚選択", count);
    if (card_type && *card_type)
        strncpy(pending->card_type, card_type, sizeof(pending->card_type) - 1);
    snprintf(pending->target_player_id, sizeof(pending->target_player_id),
             "p%d", tpl + 1);
    for (int i = 0; i < n_eligible && i < RB_MAX_ZONE; i++)
        pending->filtered_indices[i] = eligible[i];
    pending->n_filtered_indices = n_eligible;
    g->queue.has_pending = 1;
    cost_publish_pending(g, actor);
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── check_zone_cost_availability (handlers.rs:715-776) ───────────────────────
   The generic (non-hand) zone gate. Two divergences from the Rust it replaced:

     - it counted the WHOLE zone (`P->hand.n`, `P->deck.n`, ...) instead of
       `util::count_in_zone(player, zone, &filter, card_db)` (handlers.rs:735).
       A cost filtered to one card type therefore passed this gate on the
       strength of unrelated cards, and `execute_move_cards` then moved cards
       the cost filter rejects;
     - it read `g->p[actor]` (handlers.rs:723 resolves `cost.target`, which
       defaults to "self"), so a cost aimed at the opponent was checked against
       the wrong player's zones.

   The Q104 / Rule 10.2.1 deck_top refresh allowance (handlers.rs:753-774) is
   kept: deck_top counts the DECK, and a shortfall may be made up from the
   waitroom. */
static int check_zone_cost_availability(GameState *g, int actor,
                                        const AbilityEffect *cost,
                                        const char *source, int count) {
    const char *target = cost->target ? cost->target : "self";
    int tp = rb_resolve_target_player(g, target);
    int tpl = (tp >= 0) ? tp : actor;
    const RbPlayer *P = &g->p[tpl];
    const char *card_type = cost_card_type_any(cost);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    rb_effect_filter_subset(cost, &filter);
    /* handlers.rs:727-728 — the cost's own card_type and cost_limit replace
       whatever filter_subset derived. */
    filter.card_type[0] = '\0';
    if (card_type && *card_type)
        strncpy(filter.card_type, card_type, sizeof(filter.card_type) - 1);
    filter.has_cost_limit = 0;
    filter.cost_limit = 0;
    if (rbe_cost_limit_has(cost)) {
        filter.has_cost_limit = 1;
        filter.cost_limit = rbe_cost_limit_int(cost);
        const char *op = rbe_cost_limit_operator_str(cost);
        if (op && *op) {
            strncpy(filter.cost_op, op, sizeof(filter.cost_op) - 1);
            filter.cost_op[sizeof(filter.cost_op) - 1] = '\0';
        }
    }
    int is_deck_top = !strcmp(source, "deck_top");
    /* handlers.rs:730-734 — a deck_top cost is COUNTED against the deck. */
    const char *zone_name = is_deck_top ? "deck" : source;
    int n_cards = 0;
    const int16_t *cards = cost_zone_cards(P, zone_name, &n_cards);
    /* Rust util.rs:2218 — `Some(Zone::Deck) | Some(Zone::DeckTop) |
       Some(Zone::DeckBottom) => &player.main_deck.cards`, so
       handlers.rs:735's `count_in_zone(player, zone_name, ..)` COUNTS THE DECK.
       cost_zone_cards deliberately has no deck arm because its OTHER caller,
       validate_leaf_cost_for, must return Ok(()) for a deck-sourced cost
       (handlers.rs:209-214 gates that arm to Hand|Stage|Waitroom|Energy only) —
       widening the shared helper would make that path validate deck costs Rust
       never validates. So the deck is resolved HERE, at the one site that
       counts it, exactly as Rust's zone_cards does.

       Without this, a `count: 3` mill against a 8-card deck read
       matching == 0 and the gate REFUSED, so nothing was milled at all:
       G_cost_mills_three read "the cost mills exactly the top 3 deck cards
       (got 8 expected 5)" and "the 3 milled cards are in the waitroom
       (got 0 expected 3)" — both lines of ONE case, PL!N-bp7-006-R＋ ab#1
       (cards/abilities.json:4241-4248, source deck_top / count 3 /
       destination discard), whose printed text is 「デッキの上からカードを3枚
       控え室に置く」. */
    if (!cards && (!strcmp(zone_name, "deck") || !strcmp(zone_name, "deck_top") ||
                   !strcmp(zone_name, "deck_bottom") || !strcmp(zone_name, "main_deck"))) {
        cards = P->deck.cards;
        n_cards = P->deck.n;
    }
    int matching = cards ? cost_count_matching(&filter, cards, n_cards) : 0;
    if (matching >= count) return 1;
    if (!is_deck_top) return 0;
    n_cards = 0;
    cards = cost_zone_cards(P, "waitroom", &n_cards);
    int waitroom_matching = cards ? cost_count_matching(&filter, cards, n_cards) : 0;
    return matching + waitroom_matching >= count;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── pay_cost_move_cards ── */
/* Is an ACTIVATION cost being paid right now?
   The queue path can answer from its current entry's ability, but the INLINE
   activation path (engine.c activate_resolved_ability) creates no entry at
   all -- so every activation cost there was classified as a non-activation
   one: any-number energy opened a selection instead of paying, and optional
   fixed energy opened a pay/skip gate. `g->activation_act` is published for
   exactly the duration of that inline activation (engine.c:1244-1274), so it
   is the explicit frame flag the classification needs. */
static int cost_is_activation_context(GameState *g) {
    if (!g) return 0;
    if (g->activation_act) return 1;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries) {
        int cid = g->queue.entries[cur].card_id;
        int aidx = g->queue.entries[cur].ability_idx;
        Ability ab;
        if (rb_decode_card_ability((uint32_t)cid, aidx, &ab)) {
            int r = rb_resolver_current_ability_is_activation(&ab);
            rb_free_ability(&ab);
            return r;
        }
    }
    return 0;
}

/* DIAGNOSTIC: the gated cost kept alive across its prompt (see the pay path).
   R3e-2: stored on GameState.cost_tx.parked / choice_armed. */

/* Park an optional-cost effect for the pay/skip answer. The answer path reads
   rb_entry_cost() first and falls back to this slot (see the note at
   rb_handle_optional_cost_payment's head); an effect-driven gate (a move_cards
   child of a sequential, with no cost on the entry) has nothing else to resume
   from. Exported because the producer lives in the move executor. */
void rb_park_optional_cost(GameState *g, const AbilityEffect *cost) {
    if (!g) return;
    if (g->cost_tx.parked) rb_effect_free(g->cost_tx.parked);
    g->cost_tx.parked = cost ? rb_effect_deep_clone((AbilityEffect *)cost) : NULL;
}

/* Park a cost clone on the game's cost slot (one spelling for every producer). */
static void cost_park(GameState *g, const AbilityEffect *cost) {
    if (!g) return;
    if (g->cost_tx.parked) rb_effect_free(g->cost_tx.parked);
    g->cost_tx.parked = rb_effect_deep_clone((AbilityEffect *)cost);
}

static int pay_cost_move_cards(GameState *g, int actor, const AbilityEffect *cost) {
    const char *source = rb_effect_source_str(cost) ? rb_effect_source_str(cost) : "";
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PAY_MC] src='%s' count=%d hand=%d optional=%d\n",
                source, cost->count, g->p[actor].hand.n, cost->is_optional);
    int is_any_number = eff_bool(cost, "any_number", 0);
    /* handlers.rs:786 `let count = cost.count.unwrap_or(1) as usize;`
       `unwrap_or(1)` supplies the default ONLY when the field is ABSENT, so an
       explicit Some(0) survives as 0. In the C the absent sentinel is -1
       (include/rabuka.h: "int count;  ... -1 = none"; vm.c:440 initialises
       every decoded effect to -1 and vm.c:720 overwrites it only when the wire
       actually carries the field), and rb_effect_count_or is the already-
       written twin of `unwrap_or`: `e->count >= 0 ? e->count : default`.
       The `> 0` test collapsed "absent" together with a legitimate 0.

       That 0 is real, not a hole: resolver.rs:1476-1477 / resolver.c:637-642
       CLAMP a per-unit cost reduction to zero (`saturating_sub`, then
       `cost.count = Some(next)`), and 「成功ライブ1枚につきコスト1減る」
       (PL!SP-pb1-007) with 3 success lives lands on exactly 3-3=0. Rust then
       asks for ZERO cards at handlers.rs:521/594-599
       (`effective_count = if is_any_number { 0 } else { count }`), and the
       prompt the player sees carries count 0. The `> 0` form turned that
       clamped zero back into 1, so a free cost asked for a card. */
    int count = rb_effect_count_or(cost, 1);
    const char *card_type = cost_card_type_any(cost);
    int optional = cost->is_optional;
    const char *target = cost->target ? cost->target : "self";
    int tp = rb_resolve_target_player(g, target);
    int tpl = (tp >= 0) ? tp : actor;
    RbPlayer *P = &g->p[tpl];
    int same_unit = eff_bool(cost, "same_unit_name", 0);
    int is_from_hand = !strcmp(source, "hand") && !same_unit;
    int is_all = eff_bool(cost, "all", 0);
    /* 「このカードを手札から控え室に置く」 — a mandatory, fixed-count
       self-discard. Rust handlers.rs:776-780 computes exactly this and
       handlers.rs:800-820 then SKIPS the hand-selection offer for it, so no
       prompt is opened and the activating card itself is paid
       (engine/src/ability/move_cards.rs:958-982). */
    int hand_self_cost = is_from_hand && eff_bool(cost, "self_cost", 0) &&
                         !optional && !is_any_number;
    int is_activation = cost_is_activation_context(g);

    /* Optional stage-move costs: emit pay/skip gate first.
       handlers.rs:326-332 (gate_optional_stage_cost) counts stage members with
       `cost.filter_subset()` and `filter.matches(card_db, id, true)` -- i.e.
       card_type, group_names, cost_limit, characters, exclude_characters,
       exclude_self and cost_values ALL apply, and `true` is util.rs's
       `skip_empty` (drop the -1 slots), not a cost-only relaxation.

       The C compared `group_names` ALONE, so any other filter field was
       invisible to the eligibility count. The corpus card PL!SP-pb1-011-P
       (ab#0, printed 「『鬼塚冬毬』以外の『Liella!』のメンバー1人をステージから
       控え室に置いてもよい」) carries exclude_characters:["鬼塚冬毬"], so with
       ONLY herself on stage the C counted 1 >= count and opened the pay/skip
       gate asking the player to sacrifice the one member the printed text
       excludes; Rust counted 0, matched < count, and took the declined branch
       (handlers.rs:333-341) WITHOUT opening a prompt. Both paired positives
       (the same card plus a non-excluded Liella! member, and Wonderful Rush's
       group-filtered gate) are unaffected -- see tests/test_audit_triggers.c A5. */
    if (optional && !is_activation && !is_from_hand &&
        (!strcmp(source, "stage") || !strcmp(source, "discard"))) {
        /* handlers.rs:740-817 gate_optional_zone_cost: the pay/skip gate
           exists for BOTH Stage and Discard sources. The C had the Stage arm
           only, so a 「控え室にある…2枚を好きな順番でデッキの下に置いてもよい」
           cost (PL!N-bp3-009-R＋, PL!-bp8-014-N, …) executed with no gate at
           all: the player was never offered the choice and the gated reward
           fired whether or not anything was paid. */
        int is_stage = !strcmp(source, "stage");
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
        if (!ids) return 0;
#else
        int ids[RB_MAX_ZONE];
#endif
        int n_ids = 0;
        if (is_stage) {
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] != RB_EMPTY_SLOT) ids[n_ids++] = P->stage[i];
        } else {
            for (int i = 0; i < P->discard.n && n_ids < RB_MAX_ZONE; i++)
                ids[n_ids++] = P->discard.cards[i];
        }
        int matching = 0;
#ifdef RB_PROFILE_TIGHT
        RbCardFilter *gate_filter = (RbCardFilter *)malloc(sizeof(*gate_filter));
        if (gate_filter) {
            rb_effect_filter_subset(cost, gate_filter);
            matching = rb_count_matching_filter(gate_filter, ids, n_ids);
            free(gate_filter);
        }
#else
        RbCardFilter gate_filter;
        rb_effect_filter_subset(cost, &gate_filter);
        /* rb_count_matching_filter returns n when has_filter is 0, so a
           filterless optional zone cost still counts every card. */
        matching = rb_count_matching_filter(&gate_filter, ids, n_ids);
#endif
        if (matching < count) {
            return cost_auto_decline(g);
        }
        if (is_stage) {
            /* Park the gated cost so the ANSWER can find it: the inline path
               has no queue entry, so rb_entry_cost() is NULL when the gate is
               answered and rb_handle_optional_cost_payment falls back to this
               slot (cost.c:2258). The change_state gate below already parks it;
               the move_cards gate did not, so a paid stage cost executed NOTHING
               (measured D20: [OPT_PAY] action=(null), no second [PAY_MC], the
               chosen stage member never left the stage). */
            cost_park(g, cost);
            emit_pay_skip_gate(g, actor, cost,
                               "Put members from stage to waitroom (or skip)?",
                               1, "OptionalCost");
        } else {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, desc, 128);
            if (!desc) return 1;
#else
            char desc[128];
#endif
            snprintf(desc, 128,
                     "Put %d card(s) from the waiting room to %s (or skip)?",
                     count, rb_effect_dest_str(cost) ? rb_effect_dest_str(cost) : "discard");
            emit_pay_skip_gate(g, actor, cost, desc, 1, "OptionalCost");
        }
        return 1;
    }

    /* handlers.rs:1577-1590 / move/selection.rs:269-283 -- the MOVE EXECUTOR's
       own optional-source gate. It covers ENERGY sources (energy/energy_zone
       and energy_deck), which the stage/discard block above does not, so an
       optional 「エネルギー置き場にあるエネルギー1枚をエネルギーデッキに置いて
       もよい」 cost was paid silently: no prompt was offered to pay or skip and
       the gated reward fired either way (PL!SP-bp7-027-L, PL!S-bp7-023-L).
       The accepted answer re-enters through the pay path below with
       optionality stripped (handlers.rs:2101-2115). */
    if (optional && !is_activation && !is_from_hand) {
        extern int rb_move_optional_gate_source(const char *zone_str);
        extern int rb_move_gate_optional_source(GameState *g, int actor,
                                               const AbilityEffect *e,
                                               const char *zone_str, int count);
        if (rb_move_optional_gate_source(source)) {
            cost_park(g, cost);
            rb_move_gate_optional_source(g, actor, cost, source, count);
            return 1;
        }
    }

    /* All-hand discard */
    if (is_from_hand && is_all) {
        int hand_len = P->hand.n;
        int is_optional = (optional || is_any_number) && !is_activation;
        if (hand_len == 0) {
            /* Rust offer_all_hand_discard (handlers.rs:326) only offers the
               yes/no choice when the hand holds cards; an empty hand auto-skips
               and opens NOTHING. */
            return cost_auto_decline(g);
        }
        RbChoice *pending = &g->queue.pending;
        memset(pending, 0, sizeof(*pending));
        pending->kind = RB_CHOICE_SELECT_TARGET;
        snprintf(pending->description, sizeof(pending->description),
                 "Discard entire hand (%d cards)?", hand_len);
        /* W2b. This prompt IS Rust's `Choice::SelectTarget { target:
           "pay_cost_all:discard_all" }` (cost/handlers.rs:378-388) and the target IS
           the routing key: choice.rs:2816-2818 dispatches on
           `SelectTargetKind::from_str(target)`, and enums.rs:705 spells it with a
           COLON. The C set `kind` and left `target` all-zero, so BOTH dispatchers
           (choice.c:5037 on `pending.target`, choice.c:3837 on `tgt`) had nothing to
           match and `rb_handle_pay_cost_all_discard` was unreachable for the 2
           corpus nodes measured by `make w-census`
           (PL!N-bp5-021-N and PL!N-bp5-028-L, ability #0 each).
           BLOCKED-ON choice.c:5037 / :3837 routes through
           `rb_select_target_kind_from_str`, which is exact -- so this producer MUST
           land with them or the routing fix stays inert.
           `pending` was memset two lines above, so this writes into a known-empty
           64-byte field; `sizeof(pending->target)` is the correct bound. */
        snprintf(pending->target, sizeof(pending->target), "%s",
                 "pay_cost_all:discard_all");
        pending->allow_skip = is_optional;
        pending->route = RB_ROUTE_OPTIONAL_COST;
        g->queue.has_pending = 1;
        g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
        cost_publish_pending(g, actor);
        return 1;
    }

    /* From hand with filtering. A mandatory self-discard never reaches here
       (handlers.rs:800-812) — it is paid directly below. */
    if (is_from_hand && !hand_self_cost) {
        int is_same_group_name = rbe_group_reference_str(cost) &&
                                  !strcmp(rbe_group_reference_str(cost), "same_group_name");
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, matching_indices, RB_MAX_HAND);
        if (!matching_indices) return 0;
#else
        int matching_indices[RB_MAX_HAND];
#endif
        int n_matching = 0;

        if (is_same_group_name) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(const char *, group_names_buf, 32);
            RB_TIGHT_HEAP_ARRAY(int, group_counts, 32);
            if (!group_names_buf || !group_counts) return 0;
#else
            const char *group_names_buf[32];
            int group_counts[32];
#endif
            int n_groups = 0;
            /* The STORED group field is empty for every card in cards.bin; the
               engine's `card.group` is DERIVED from the series and exposed by
               rb_card_group_name (handlers.rs:884-895 reads Card.group). */
            for (int i = 0; i < P->hand.n && n_groups < 32; i++) {
                int cid = P->hand.cards[i];
                const char *gn = rb_card_group_name(cid);
                if (!gn || !*gn) continue;
                int found = -1;
                for (int g = 0; g < n_groups; g++)
                    if (!strcmp(group_names_buf[g], gn)) { found = g; break; }
                if (found < 0) {
                    found = n_groups++;
                    group_names_buf[found] = gn;
                    group_counts[found] = 0;
                }
                group_counts[found]++;
            }
            for (int i = 0; i < P->hand.n && n_matching < RB_MAX_HAND; i++) {
                int cid = P->hand.cards[i];
                const char *gn = rb_card_group_name(cid);
                if (!gn || !*gn) continue;
                for (int g = 0; g < n_groups; g++) {
                    if (!strcmp(group_names_buf[g], gn) && group_counts[g] >= count) {
                        matching_indices[n_matching++] = i;
                        break;
                    }
                }
            }
        } else {
            int has_cost_limit = rbe_cost_limit_has(cost);
            int cost_limit_val = rbe_cost_limit_int(cost);
            const char *group_names_cost = rbe_group_names_str(cost);
            const char *chars = rbe_characters_str(cost);
            /* handlers.rs:423-425 hands the filter the LIMIT and the
               OPERATOR, and util::card_matches_cost_limit defaults to `<=`
               (util.rs). The C compared `c.cost != atoi(cost_limit)`, i.e. an
               implicit `=`, so 「コスト4以下」 only ever accepted a card whose
               printed cost was exactly 4 and rejected every cheaper card. */
            const char *cost_limit_op = rbe_cost_limit_operator_str(cost);
            if (!cost_limit_op || !*cost_limit_op) cost_limit_op = rbe_operator_str(cost);
            for (int i = 0; i < P->hand.n && n_matching < RB_MAX_HAND; i++) {
                int cid = P->hand.cards[i];
                int match = 1;
                if (card_type && *card_type && !rb_card_matches_type(cid, card_type)) match = 0;
                if (match && has_cost_limit &&
                    !rb_card_matches_cost_limit(cid, cost_limit_val, cost_limit_op))
                    match = 0;
                if (match && group_names_cost && *group_names_cost)
                    if (!card_matches_any_group(cid, group_names_cost)) match = 0;
                if (match && chars && *chars)
                    if (!card_matches_any_character(cid, chars)) match = 0;
                if (match) matching_indices[n_matching++] = i;
            }
        }

        /* handlers.rs:476-480, the last statement of hand_cost_matching_indices
         * before it returns `(indices, is_same_group_name)`:
         *     let indices = if distinct_should_dedupe(cost.distinct_any()) {
         *         dedupe_by_normalized_name(&indices, |&i| pl.hand.cards[i], card_db)
         *     } else { indices };
         * It runs on BOTH branches (Rust applies it to the whole `indices`, not
         * to the else-arm only), so it is placed after the if/else here too.
         * REACHABILITY (measured with the engine's own decoder over the corpus):
         * 2 of the 901 decoded cost nodes carry `distinct`, and both are exactly
         * this shape -- move_cards { source: hand, count: 3, optional: true,
         * distinct: "card_name", group_names: <X>, destination: discard }, i.e.
         * 「手札の名前の異なる『<X>』のメンバーカードを3枚控え室に置いてもよい」
         * (PL!-pb2-018-P＋ and its -R＋ sibling). The checklist's older "0 of 138
         * costs carry distinct" counted only TOP-LEVEL costs; the nodes live on
         * the abilities' costs and the count over all decoded cost nodes is 2. */
        if (rb_distinct_should_dedupe(cost_distinct_type(cost)) && n_matching > 1) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, deduped, RB_MAX_HAND);
            if (!deduped) return 0;
#else
            int deduped[RB_MAX_HAND];
#endif
            int n_deduped = cost_dedupe_indices_by_name(P, matching_indices,
                                                        n_matching, deduped,
                                                        RB_MAX_HAND);
            for (int i = 0; i < n_deduped; i++) matching_indices[i] = deduped[i];
            n_matching = n_deduped;
        }

        int is_optional = (optional || is_any_number) && !is_activation;

        if (!is_any_number && n_matching < count) {
            /* handlers.rs:513-523 — an optional hand cost short of `count`
               auto-skips: no prompt, cost_paid=true, result=false. */
            if (rb_debug_enabled("RB_MOVE_DEBUG")) {
                fprintf(stderr, "[PAY_MC_SHORT] n_matching=%d count=%d optional=%d\n",
                        n_matching, count, is_optional);
                for (int i = 0; i < P->hand.n; i++) {
                    const char *hgn = rb_card_group_name(P->hand.cards[i]);
                    fprintf(stderr, "  hand[%d]=%d grp='%s'\n", i, P->hand.cards[i],
                            hgn && *hgn ? hgn : "-");
                }
            }
            if (is_optional) return cost_auto_decline(g);
            return 0;
        }
        if (is_any_number && n_matching == 0) {
            if (is_optional) return cost_auto_decline(g);
            return 1;
        }

        int effective_count = is_any_number ? 0 : count;
        int max_str = is_any_number ? (eff_bool(cost, "max", 0) ? (count < n_matching ? count : n_matching) : n_matching) : n_matching;

#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, desc, 256);
        RB_TIGHT_HEAP_ARRAY(char, desc_ja, 256);
        if (!desc || !desc_ja) return 0;
#else
        char desc[256];
        char desc_ja[256];
#endif
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, filter_desc, 128);
        if (!filter_desc) return 0;
#else
        char filter_desc[128];
#endif
        cost_filter_desc(cost, 0, filter_desc, 128);
        /* handlers.rs:575-578 — only a hand->waitroom/discard cost announces
           the destination; every other shape prints no suffix. */
        const char *dest_opt = rb_effect_dest_str(cost);
        int is_hand_to_waitroom = !strcmp(source, "hand") && dest_opt &&
            (!strcmp(dest_opt, "discard") || !strcmp(dest_opt, "waitroom"));
        const char *dest_str = is_hand_to_waitroom ? " to waitroom" : "";
        if (is_any_number) {
            snprintf(desc, 256,
                     "Select any number of %s%s from hand (0-%d)%s (or skip)",
                     cost_card_plural(max_str), filter_desc, max_str, dest_str);
        } else {
            snprintf(desc, 256,
                     "Select %d %s%s%s%s",
                     effective_count, cost_card_plural(effective_count),
                     filter_desc, dest_str, is_optional ? " (or skip)" : "");
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(char, filter_desc_ja, 128);
        if (!filter_desc_ja) return 0;
#else
        char filter_desc_ja[128];
#endif
        cost_filter_desc(cost, 1, filter_desc_ja, 128);
        if (is_any_number)
            snprintf(desc_ja, 256,
                     "手札から任意枚控え室に置く%s（スキップ可）", filter_desc_ja);
        else
            snprintf(desc_ja, 256, "手札から%d枚%s控え室に置く%s",
                     effective_count, filter_desc_ja,
                     is_optional ? "（スキップ可）" : "");

        RbChoice *pending = &g->queue.pending;
        memset(pending, 0, sizeof(*pending));
        pending->kind = RB_CHOICE_SELECT_CARD;
        strncpy(pending->zone, "hand", sizeof(pending->zone) - 1);
        pending->count = effective_count;
        pending->allow_skip = is_optional;
        /* The answer re-asks while moved < the cost's count
           (choice/payment.rs:311-316, cost_max_cap). There is no queue entry on
           the inline activation path, so carry the cap on the prompt. An ABSENT
           count is Rust's `unwrap_or(usize::MAX)` -- NO cap -- not the
           `unwrap_or(1)` default used for the prompt's own count above; an
           up-to-N cost whose count lives in `max` must keep re-asking. */
        pending->max_count = (is_any_number && cost->count > 0) ? cost->count : 0;
        pending->route = RB_ROUTE_SELECT_CARDS;
        /* handlers.rs:1134-1138 + :1170 — `filtered_indices` is Some ONLY for
           `is_same_group_name`; every other hand move-card cost carries
           `None` and applies its card_type/group/cost_limit/characters filter
           at answer time over the RAW hand. Publishing matching_indices here
           narrowed the C's index space to matching cards, which surfaced as a
           spurious `PF` canonical line where Rust emitted none (26+
           `PH Perform (1st) 1` vs `PF 0` divergences after A pass 1) and made
           answer indices map to the wrong hand card when non-matching cards
           preceded a match. The is_same_group_name arm below is the sole
           publisher, exactly as in Rust. */
        strncpy(pending->description, desc, sizeof(pending->description) - 1);
        /* handlers.rs:614-626 builds the JA prompt from the SAME
           cost_filter_desc_ja whose twin this file previously lacked, and
           attaches it with `.description_ja(Some(..))`. */
        strncpy(pending->description_ja, desc_ja, sizeof(pending->description_ja) - 1);
        if (card_type && *card_type)
            strncpy(pending->card_type, card_type, sizeof(pending->card_type) - 1);
        /* handlers.rs:1134-1138 + :1170 -- a same_group_name cost carries its
           matched hand positions as the prompt's filtered_indices
           (`.filtered_indices(if is_same_group_name { Some(matching_indices) }
           else { None })`), and the answer path maps through them. Without the
           list the prompt's index space was the RAW hand, so every card in
           hand was selectable and the answer could name an ineligible one. */
        if (is_same_group_name) {
            for (int i = 0; i < n_matching && i < RB_MAX_ZONE; i++)
                pending->filtered_indices[i] = matching_indices[i];
            pending->n_filtered_indices = n_matching;
        }
        const char *group_names_cost = rbe_group_names_str(cost);
        if (group_names_cost && *group_names_cost)
            strncpy(pending->filter_group, group_names_cost, sizeof(pending->filter_group) - 1);
        /* handlers.rs:596-613 hands the cost's own filter to the choice. The
           C prompt carried only card_type + group_names, so the answer side
           (choice.c rb_resolver_handle_select_card →
           rb_resolver_execute_selected_cards_from_zone, which reads
           ch->cost_limit / ch->cost_limit_op / ch->characters) could not see
           「コスト4以下」 or 「〜のカード」 at all: an over-cost card stayed
           selectable and a card the cost filter rejects was accepted. */
        {
            if (rbe_cost_limit_has(cost)) {
                pending->cost_limit = rbe_cost_limit_int(cost);
                const char *op = rbe_cost_limit_operator_str(cost);
                if (!op) op = rbe_operation_str(cost);
                if (op && *op)
                    strncpy(pending->cost_limit_op, op, sizeof(pending->cost_limit_op) - 1);
            }
            const char *chars = rbe_characters_str(cost);
            if (chars && *chars) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, cbuf, 256);
                if (!cbuf) return 0;
#else
                char cbuf[256];
#endif
                strncpy(cbuf, chars, 256 - 1);
                cbuf[256 - 1] = '\0';
                char *tok = strtok(cbuf, ",");
                while (tok && pending->n_characters < 16) {
                    strncpy(pending->characters[pending->n_characters], tok,
                            sizeof(pending->characters[0]) - 1);
                    pending->n_characters++;
                    tok = strtok(NULL, ",");
                }
            }
            snprintf(pending->target_player_id, sizeof(pending->target_player_id),
                     "p%d", tpl + 1);
        }
        g->queue.has_pending = 1;
        g->queue.pending.route = RB_ROUTE_SELECT_CARDS;
        cost_publish_pending(g, actor);
        return 1;
    }

    /* 「このカードを手札から控え室に置く」 — pay the activating card itself.
       Mirrors engine/src/ability/move_cards.rs:958-982: remove the activating
       card from hand (or, if it already left hand, from the waitroom). Rust
       reports an error when it is in neither, so the C port refuses too. */
    if (hand_self_cost) {
        int card_id = g->activating_card;
        if (card_id < 0) return 0;
        RbBag *from = NULL;
        for (int i = 0; i < P->hand.n; i++)
            if (P->hand.cards[i] == card_id) { from = &P->hand; break; }
        if (!from)
            for (int i = 0; i < P->discard.n; i++)
                if (P->discard.cards[i] == card_id) { from = &P->discard; break; }
        if (!from) return 0;
        int pos = 0;
        while (pos < from->n && from->cards[pos] != card_id) pos++;
        for (int i = pos; i + 1 < from->n; i++) from->cards[i] = from->cards[i + 1];
        from->n--;
        const char *dst = rb_effect_dest_str(cost) ? rb_effect_dest_str(cost) : "discard";
        if (!strcmp(dst, "discard") || !strcmp(dst, "waitroom"))
            bag_push(&P->discard, card_id);
        else if (!strcmp(dst, "energy_deck"))
            bag_push(&P->energy_deck, card_id);
        else if (!strcmp(dst, "energy"))
            bag_push(&P->energy, card_id);
        else if (!strcmp(dst, "hand"))
            bag_push(&P->hand, card_id);
        else if (!strcmp(dst, "deck"))
            bag_push(&P->deck, card_id);
        g->mods.last_cost_discard_count = 1;
        return 1;
    }

    /* handlers.rs:838-847 — the generic zone path. A same-unit cost is routed
       to its own offer FIRST (it needs a unit-grouped candidate set, not the
       generic zone count), then every other non-empty source is gated on
       check_zone_cost_availability. */
    if (*source) {
        if (same_unit)
            return offer_same_unit_cost(g, actor, cost, count, optional, is_activation);
        if (!check_zone_cost_availability(g, actor, cost, source, count)) return 0;
    }

    return execute_move_cards(g, actor, cost) >= 0;
}

/* ── pay_cost_change_state ── */
static int pay_cost_change_state(GameState *g, int actor, const AbilityEffect *cost) {
    g->n_last_cost_waited_members = 0;
    const char *sc = rbe_state_change_str(cost);
    const char *state_change = sc ? sc : "";
    const char *target = cost->target ? cost->target : "self";
    int optional = cost->is_optional;
    int count = cost->count > 0 ? cost->count : 1;
    int exclude_self = eff_bool(cost, "exclude_self", 0);
    const char *card_type = cost_card_type_any(cost);
    const char *group_names = rbe_group_names_str(cost);
    int self_cost = eff_bool(cost, "self_cost", 0);
    int tp = rb_resolve_target_player(g, target);
    int tpl = (tp >= 0) ? tp : actor;
    int is_activation = cost_is_activation_context(g);

    /* Optional gate for wait-state costs — emit pay/skip prompt and return */
    if (optional && !is_activation && !strcmp(state_change, "wait")) {
        int pos[RB_STAGE_SIZE];
        int n = get_change_state_candidates(g, tpl, target, card_type,
                                            group_names, exclude_self,
                                            self_cost, 0, "active",
                                            pos, RB_STAGE_SIZE);
        if (n == 0) return cost_auto_decline(g);   /* no eligible active target -> optional skip (Q315) */
        cost_park(g, cost);
        emit_pay_skip_gate(g, actor, cost,
                           "Put this member to wait state", 1, "OptionalCost");
        return 1;
    }

    /* handlers.rs:917 -- `if state_change == "wait" {`. The MANDATORY arm is
     * gated on that exact string, so a change_state cost whose state_change is
     * anything else does NOTHING in Rust and falls through to Ok(()) at
     * handlers.rs:970. The C ran the candidate scan unconditionally and
     * carried a second, Rust-absent `rest`/`rested` branch that wrote
     * orientation "rest" -- a state the cost vocabulary never produces and that
     * no Rust site writes from a cost. Both halves go here so the C matches: a
     * non-"wait" state_change is a no-op that reports success.
     *
     * REACHABILITY, measured over cards/abilities.json (985 unique abilities;
     * nested cost+effect keys walked, NOT a top-level key census):
     * state_change on a COST node is "wait" 53 of 53; "active" appears 59 times
     * and every one of those is on an EFFECT node; 0 nodes anywhere in the
     * corpus carry "rest" or "rested". So VERIFIED-NOOP: 0 -- the arms were
     * dead, not merely rare. The guard is still Rust's, so a regenerated corpus
     * cannot make the C write a state Rust cannot. */
    if (strcmp(state_change, "wait") != 0) return 1;

    /* Rule 9.4.2.3: the wait cost is payable only in full -- no active
       candidate means it cannot be paid at all (Rust returns Err here). */
    /* Mandatory cost: resolve all eligible candidates */
    int pos[RB_STAGE_SIZE];
    int n = get_change_state_candidates(g, tpl, target, card_type,
                                        group_names, exclude_self,
                                        self_cost, 1, "active",
                                        pos, RB_STAGE_SIZE);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PAY_CS] actor=%d tpl=%d target=%s ct=%s sc=%d count=%d n=%d act=%d\n",
                actor, tpl, target ? target : "-", card_type ? card_type : "-",
                self_cost, count, n, g->activating_card);
    if (n == 0) return 0;   /* handlers.rs:936-938 -- Err, the cost cannot be paid */

    if (n <= count) {
        /* handlers.rs:940-949 -- with no more than `count` candidates every one
         * of them is waited, and each joins last_cost_waited_members. */
        for (int i = 0; i < n; i++) {
            int cid = pos[i];
            /* handlers.rs:940-949 calls gs.set_orientation(card_id, "wait"),
               which records the transition in recently_state_changed and
               turn_state_changes (state_changes.rs:113-149). The raw modifier
               write here left a paid self-wait out of both logs. */
            rb_set_orientation(g, cid, "wait");
            g->last_cost_waited_members[g->n_last_cost_waited_members++] = (int16_t)cid;
        }
    } else {
        /* Rule 9.6.3: the prompt chooses the cost's targets; Rule 9.6.3.1:
           with the number specified, exactly `count` must be chosen (this
           branch is reached only when more than `count` candidates exist). */
        /* Emit select_cards choice for player to pick exactly `count` members */
        char desc[128];
        char desc_ja[128];
        snprintf(desc, sizeof(desc), "Select %d stage member(s) to %s", count, state_change);
        snprintf(desc_ja, sizeof(desc_ja),
                 "ウェイトにするステージメンバーを%d体選択", count);

        RbChoice *pending = &g->queue.pending;
        memset(pending, 0, sizeof(*pending));
        pending->kind = RB_CHOICE_SELECT_CARD;
        strncpy(pending->zone, "stage", sizeof(pending->zone) - 1);
        pending->count = count;
        pending->allow_skip = 0;
        pending->route = RB_ROUTE_SELECT_CARDS;
        strncpy(pending->description, desc, sizeof(pending->description) - 1);
        if (card_type && *card_type)
            strncpy(pending->card_type, card_type, sizeof(pending->card_type) - 1);
        if (group_names && *group_names)
            strncpy(pending->filter_group, group_names, sizeof(pending->filter_group) - 1);
        g->queue.has_pending = 1;
        g->cost_tx.stage_select_intent = 1;
    }
    return 1;
}

/* ── pay_cost_inner ── */
static int pay_cost_inner_from(GameState *g, int actor, const AbilityEffect *cost,
                               int start_idx_override) {
    if (!cost) return 1;

    /* handlers.rs:974-975 —
     *     let mut dbg = AbDebug::new();
     *     dbg.cost_pay(cost, true);
     * the FIRST two statements of pay_cost_inner, ahead of the `match
     * cost.action` dispatch and therefore ahead of every arm below, including
     * the SequentialCost arm. Rust builds a FRESH AbDebug per invocation (a
     * stack local, `indent: 0`), so these lines carry no indent pad and do not
     * ride resolve_ability's tracer: reproduced here with a by-value
     * `RbAbDebug dbg` — it is a COMPLETE struct in include/rabuka.h, so it must
     * never be declared as a pointer — exactly as condition.c:602 and
     * resolver.c:717 do for their own per-call tracers. The tracer shares the
     * one global 256-line ABILITY_DEBUG buffer (debug.rs:66), flushed later by
     * rb_resolver_resolve_ability (resolver.c:1198-1199), as in Rust.
     *
     * `true` is Rust's literal second argument: pay_cost_inner reports the
     * cost as paid on entry, BEFORE any arm runs, so a cost that later fails
     * still emits "... U+2192 OK". Reproduced verbatim: the FAIL spelling
     * exists in the tracer (debug.rs:158) but nothing in Rust ever passes it.
     * The arrow itself lives in debug.c as an explicit \xE2\x86\x92 escape;
     * it is named here in words so no literal U+2192 enters this file. */
    RbAbDebug dbg;
    rb_abdebug_init(&dbg);
    rb_abdebug_cost_pay(&dbg, cost, 1);

    /* Rule 9.4.2 / Q234: SequentialCost — validate all, then pay in order */
    if (cost_is_sequential(cost)) {
        int start_idx = 0;
        if (start_idx_override >= 0) {
            start_idx = start_idx_override;
        } else {
            int cur = g->queue.cur;
            if (cur >= 0 && cur < g->queue.n_entries)
                start_idx = g->queue.entries[cur].cost_paid_index;
        }
        for (int i = start_idx; i < cost->n_child; i++)
            if (!validate_cost(g, actor, cost->child[i]))
                return 0;

        int had_binary_auto_pay = 0;
        for (int i = start_idx; i < cost->n_child; i++) {
            const AbilityEffect *sub = cost->child[i];
            int is_binary = sub->is_optional && has_skip_prompt(sub);
            int has_choice_ahead = 0;
            for (int j = i + 1; j < cost->n_child; j++)
                if (!has_skip_prompt(cost->child[j])) { has_choice_ahead = 1; break; }
            if (is_binary && has_choice_ahead) {
                /* Defer: auto-pay without a prompt (clone + strip optionality,
                   mirrors Rust pending_deferred_costs.push(auto)) */
                if (!rb_effect_vec_reserve(&g->queue.pending_deferred_costs,
                                           &g->queue.pending_deferred_costs_cap,
                                           g->queue.n_pending_deferred_costs + 1))
                    return 0;
                AbilityEffect *deferred = rb_effect_deep_clone(sub);
                if (!deferred) return 0;
                deferred->is_optional = 0;
                g->queue.pending_deferred_costs[g->queue.n_pending_deferred_costs++] = deferred;
                /* Open the batch: remember which card it belongs to so the
                   deferred `self_cost` leg still finds the member being placed
                   when the batch is paid from the choice epilogue. */
                if (g->queue.n_pending_deferred_costs == 1) {
                    int host = g->activating_card;
                    if (host < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
                        g->queue.entries[g->queue.cur].card_id >= 0)
                        host = g->queue.entries[g->queue.cur].card_id;
                    g->cost_tx.deferred_host = host;
                }
                had_binary_auto_pay = 1;
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[SEQ_COST] i=%d action=%s opt=%d DEFERRED\n",
                            i, rb_effect_action_str(sub) ? rb_effect_action_str(sub) : "-", sub->is_optional);
            } else {
                int ok = pay_cost_inner_from(g, actor, sub, -1);
                if (rb_debug_enabled("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[SEQ_COST] i=%d action=%s opt=%d ok=%d pending=%d\n",
                            i, rb_effect_action_str(sub) ? rb_effect_action_str(sub) : "-", sub->is_optional, ok,
                            g->queue.has_pending);
                if (!ok) return 0;
            }
            /* Update cost_paid_index on the current queue entry */
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].cost_paid_index = i + 1;
            /* If a pending choice was emitted, override its description to
               show the combined (auto-paid + pending) cost text */
            if (g->queue.has_pending && had_binary_auto_pay) {
                RbChoice *pending = &g->queue.pending;
                (void)pending;
                had_binary_auto_pay = 0;
            }
            if (g->queue.has_pending) {
                /* The entry may be cleared before the answer arrives; own the
                   remaining sequential legs so the choice epilogue can pay
                   them (Rust finalize_choice -> finish_sequential_cost). */
                if (i + 1 < cost->n_child) {
                    rb_seq_cost_clear(g);
                    g->cost_tx.seq_resume = rb_effect_deep_clone((AbilityEffect *)cost);
                    g->cost_tx.seq_index = i + 1;
                }
                return 1;
            }
        }
        return 1;
    }

    /* ChoiceCondition */
    if (rb_effect_action_type(cost) == RB_ACTION_CHOICE_CONDITION) {
        /* handlers.rs:1711-1733: offer only the branches payable right now, and
           refuse payment when none is (auto abilities reach payment without the
           activation-time validation). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_2D(char, opts, 8, 128);
        if (!opts) return 0;
#else
        char opts[8][128];
#endif
        int n_opts = 0;
        g->cost_tx.n_choice_indices = 0;
        for (int i = 0; i < cost->n_child && n_opts < 8; i++) {
            AbilityEffect *branch = cost->child[i];
            if (!branch) continue;
            if (!choice_cost_branch_payable(g, branch, g->activating_card, 0))
                continue;
            if (branch->text) {
                strncpy(opts[n_opts], branch->text, sizeof(opts[0]) - 1);
                opts[n_opts][sizeof(opts[0]) - 1] = '\0';
                g->cost_tx.choice_indices[n_opts] = i;
                n_opts++;
            }
        }
        g->cost_tx.n_choice_indices = n_opts;
        if (n_opts == 0) {
            RB_DEBUG_LOG("[CHOICE_COST] no payable branch — refusing payment\n");
            return 0;
        }
        /* Park the cost so the ANSWER can pay the chosen option. Rust reads it
           back from gs.entry_cost() (target.rs pending_choice_cost_options);
           the inline activation path has no queue entry, so the parked clone
           is the C carrier (same keepalive purpose as the gate parks above). */
        { cost_park(g, cost); g->cost_tx.choice_armed = 1; }
        char desc[256] = "Choose cost option: ";
        for (int i = 0; i < n_opts; i++) {
            if (i > 0) strncat(desc, " OR ", sizeof(desc) - strlen(desc) - 1);
            strncat(desc, opts[i], sizeof(desc) - strlen(desc) - 1);
        }

        RbChoice *pending = &g->queue.pending;
        memset(pending, 0, sizeof(*pending));
        pending->kind = RB_CHOICE_SELECT_TARGET;
        strncpy(pending->target, "choice_condition", sizeof(pending->target) - 1);
        strncpy(pending->description, desc, sizeof(pending->description) - 1);
        /* The option TEXTS ride the generic string-option slot (the same one
           or_card_types uses), because the pending-choice action generator
           (game_setup.rs:1250-1541 choice_option_actions) offers one row per
           option and the C has nowhere else to keep them. Rust keeps them in
           Choice::SelectTarget.options. */
        pending->n_heart_options = 0;
        for (int i = 0; i < n_opts && i < 8; i++) {
            strncpy(pending->heart_options[i], opts[i],
                    sizeof(pending->heart_options[i]) - 1);
            pending->n_heart_options++;
        }
        pending->allow_skip = 0;
        pending->route = RB_ROUTE_CHOICE_COST;
        g->queue.has_pending = 1;
        g->queue.pending.route = RB_ROUTE_CHOICE_COST;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            g->queue.entries[g->queue.cur].choice_card_no = RB_ROUTE_CHOICE_COST;
        cost_publish_pending(g, actor);
        return 1;
    }

    /* MoveCards */
    if (cost_is_move_cards(cost)) return pay_cost_move_cards(g, actor, cost);

    /* ChangeState */
    if (cost_is_change_state(cost)) return pay_cost_change_state(g, actor, cost);

    /* Rule 5.9 / Rule 9.4.2 / Q215: paying N energy waits N ACTIVE energy
       cards, and Rule 9.4.2.3 makes an unpayable energy cost impossible --
       an optional one auto-skips, it never half-pays. */
    /* PayEnergy */
    if (cost_is_energy(cost)) {
        int energy = eff_energy_count(cost, 0);
        /* resolver.rs:1693-1708 -- the per-group activation discount is folded
           into the cost BEFORE it is paid. Reached on the queue path when the
           cost is a plain pay_energy step (the inline activation path charges
           through h_pay_energy, which folds the same way). */
        if (cost->cost_reduction_per_group > 0) {
            int groups = rb_distinct_stage_groups(g, actor);
            energy = rb_effective_activation_cost_for(g, actor, cost, groups);
        }
        const char *target = cost->target ? cost->target : "self";
        int optional = cost->is_optional;
        int any_number = eff_bool(cost, "any_number", 0);
        /* handlers.rs:1811-1822 — 「EをNつまで支払ってもよい」 (max: true,
           capped) is routed through the same one-by-one active-energy menu as
           any_number, not through the pay/skip gate that can only tap one. */
        int capped = eff_bool(cost, "max", 0);
        int tp = rb_resolve_target_player(g, target);
        int tpl = (tp >= 0) ? tp : actor;
        RbPlayer *P = &g->p[tpl];
        int is_activation = cost_is_activation_context(g);

        /* any_number / capped: show active energy for selection */
        if ((any_number || capped) && (optional || !is_activation)) {
            int active_count = rb_energy_active_count(P);
            if (active_count == 0) {
                /* handlers.rs:1765-1777 — no active energy, treat as skip. */
                return cost_auto_decline(g);
            }
            RbChoice *pending = &g->queue.pending;
            memset(pending, 0, sizeof(*pending));
            pending->kind = RB_CHOICE_SELECT_CARD;
            strncpy(pending->zone, "energy", sizeof(pending->zone) - 1);
            pending->count = 0;
            pending->allow_skip = 1;
            pending->route = RB_ROUTE_OPTIONAL_COST;
            /* handlers.rs:1781,1796 — util::active_energy_indices(player) is
               the active prefix 0..active_count; waited tail is never offerable. */
            if (active_count > RB_MAX_ZONE) active_count = RB_MAX_ZONE;
            for (int i = 0; i < active_count; i++)
                pending->filtered_indices[i] = (int16_t)i;
            pending->n_filtered_indices = active_count;
            char desc[128];
            snprintf(desc, sizeof(desc),
                     "Select energy card to pay (active: %d). Skip when done",
                     active_count);
        strncpy(pending->description, desc, sizeof(pending->description) - 1);
        /* handlers.rs:1133-1136 attaches this arm's JA prompt. */
        snprintf(pending->description_ja, sizeof(pending->description_ja),
                 "エネルギーカードを選択（アクティブ: %d）完了でスキップ", active_count);
            g->queue.has_pending = 1;
            g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
            g->cost_tx.pending_energy_payment = 0;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].choice_card_no = RB_ROUTE_OPTIONAL_COST;
            cost_publish_pending(g, actor);
            return 1;
        }

        /* Optional fixed-count energy */
        if (optional && !is_activation) {
            int active = rb_energy_active_count(P);
            if (active < energy) {
                /* handlers.rs:1119-1127 — unaffordable optional energy skips
                   without opening the pay/skip gate. */
                return cost_auto_decline(g);
            }
            /* Park the gated cost: the answer path re-derives the amount from
               the ENTRY's cost in Rust (handlers.rs:1482-1490), and the inline
               debut path has no queue entry -- this keepalive stands in for it
               (h_pay_energy's gate is the other emitter). Without it an accepted
               optional E never tapped energy (recover_live h_cl1002_accept:
               5 -> 5). */
            cost_park(g, cost);
            emit_pay_skip_gate(g, actor, cost,
                               "Pay energy (or skip)?", 1, "OptionalCost");
            return 1;
        }

        /* Baton touch zero cost */
        if (g->baton_touch_zero_cost && energy > 0) return 1;

        /* Rule 5.9.1 / 5.9.1.1: one energy icon waits one active energy card. */
        /* Actual payment */
        if (energy > 0) rb_energy_pay(P, energy);
        rb_recalc_constants(g);
        return 1;
    }

    /* EnergyCondition */
    if (cost_is_energy_condition(cost)) {
        int count = cost->count > 0 ? cost->count : 1;
        const char *target = cost->target ? cost->target : "self";
        int tp = rb_resolve_target_player(g, target);
        int tpl = (tp >= 0) ? tp : actor;
        RbPlayer *P = &g->p[tpl];
        if ((int)P->energy.n < count) return 0;
        for (int i = 0; i < count; i++) {
            /* handlers.rs:1896-1907 — Rust removes the tail via
               EnergyZone::remove_at(tail), which decrements the active count
               only for a card in the active prefix. The C popped raw and
               blindly subtracted `count`, over-dropping when waited energy
               was present. */
            int cid = rb_energy_pop_back(P);
            if (cid < 0) break;
            if (P->energy_deck.n < RB_MAX_ZONE)
                P->energy_deck.cards[P->energy_deck.n++] = cid;
        }
        return 1;
    }

    /* Reveal */
    if (cost_is_reveal(cost)) {
        const char *source = rb_effect_source_str(cost) ? rb_effect_source_str(cost) : "hand";
        const char *target = cost->target ? cost->target : "self";
        const char *card_type = cost_card_type_any(cost);
        int tp = rb_resolve_target_player(g, target);
        int tpl = (tp >= 0) ? tp : actor;
        RbPlayer *P = &g->p[tpl];
        int card_ids[RB_MAX_HAND];
        int n_ids = 0;
        int optional = eff_bool(cost, "optional", 0);
        int self_reveal = eff_bool(cost, "self_cost", 0);

        /* Hoisted out of the hand block so the PROMPT can carry them
           (handlers.rs:1306 `.cost_values(...)`). */
        int has_cost_values = 0;
        int vals[16], nvals = 0;
        if (self_reveal) {
            /* handlers.rs:129-133: 「このカードを手札から公開する」 names the
               activating card itself; the encoder carries `self_cost`, not an
               explicit count. The card must actually be in that hand. */
            int self_card = cost_self_activating_card(g);
            for (int i = 0; self_card >= 0 && i < P->hand.n; i++)
                if (P->hand.cards[i] == self_card) { card_ids[n_ids++] = self_card; break; }
        } else if (!strcmp(source, "hand")) {
            const char *group_names_cost = rbe_group_names_str(cost);
            nvals = cost_values_any(cost, vals, 16);
            has_cost_values = nvals > 0;
            for (int i = 0; i < P->hand.n && n_ids < RB_MAX_HAND; i++) {
                int cid = P->hand.cards[i];
                int match = 1;
                if (card_type && *card_type && !rb_card_matches_type(cid, card_type)) match = 0;
                if (match && has_cost_values) {
                    Card c;
                    if (rb_decode_card_by_index((uint32_t)cid, &c)) {
                        /* Rust handlers.rs:1214-1218 compares the card's
                           `cost`, falling back to `score` only when the card
                           carries no cost (`.cost.or(.score)`). Matching either
                           field independently would let a cheap member with a
                           matching printed score satisfy 「コストが10か20」. */
                        int face = c.cost ? (int)c.cost : rb_card_get_score(&c);
                        int found = 0;
                        for (int v = 0; v < nvals; v++)
                            if (face == vals[v]) { found = 1; break; }
                        if (!found) match = 0;
                        rb_free_card(&c);
                    } else match = 0;
                }
                if (match && group_names_cost && *group_names_cost)
                    if (!card_matches_any_group(cid, group_names_cost)) match = 0;
                if (match) card_ids[n_ids++] = cid;
            }
        }

        if (n_ids == 0) return 0;

        /* Dedup */
        for (int i = 0; i < n_ids; i++)
            for (int j = i + 1; j < n_ids;)
                if (card_ids[i] == card_ids[j]) {
                    card_ids[j] = card_ids[--n_ids];
                } else j++;

        int has_explicit_count = self_reveal || cost->count > 0;
        int explicit_count = self_reveal ? 1 : (cost->count > 0 ? cost->count : 1);
        if (rb_debug_enabled("RB_COST_DEBUG"))
            fprintf(stderr, "[REVEAL_COST] n_ids=%d count=%d optional=%d ctype=%s\n",
                    n_ids, explicit_count, optional, card_type ? card_type : "-");

        /* handlers.rs:1260-1283 — a mandatory reveal cost whose eligible set is
           exactly `explicit_count` wide reveals without opening a choice. */
        if (!optional && has_explicit_count && n_ids == explicit_count) {
            int effect_uses_selected =
                (rb_entry_effect(g) && effect_uses_selected_cards(rb_entry_effect(g)));
            if (!effect_uses_selected) {
                /* The inline activation path owns no queue entry, so
                   entry_effect() is NULL there. Rust also checks the entry's
                   own ABILITY effect (handlers.rs:1937-1945); the C's carriers
                   for that effect on this path are the activation wrapper's
                   second child and the parked resume slots. */
                const AbilityEffect *follow = NULL;
                if (g->activation_act && g->activation_act->n_child >= 2)
                    follow = g->activation_act->child[1];
                if (!follow) follow = rb_resolver_resume_eff(g);
                if (!follow) follow = g->queue.deferred;
                effect_uses_selected = follow && effect_uses_selected_cards(follow);
            }
            for (int i = 0; i < n_ids; i++) {
                rb_revealed_push(g, card_ids[i], RB_REVEAL_COST);
                /* handlers.rs:1285-1286 -- the SAME loop pushes into TWO lists:
                 *
                 *     gs.push_revealed_card(card_id, cost_source, false, cost_owner, "cost");
                 *     gs.push_revealed_cost_card(card_id, cost_source, false, cost_owner, "cost");
                 *
                 * The second is `revealed_cost_cards` (mod.rs:1091-1110), the
                 * cost-reveal provenance list, and the C pushed only the first.
                 * Rust reads it in four in-scope places, two of which decide
                 * real behaviour rather than display:
                 *   move/mod.rs:1955  `revealed_cost_cards.contains(&card_id)`
                 *                    -> `was_cost_revealed`, which gates whether a
                 *                    moved card pays a cost-reveal penalty;
                 *   move/mod.rs:1831 / :368  `.iter()`, the pool a move drains.
                 * `push_revealed_cost_card` appends in SET SEMANTICS
                 * (mod.rs:1090-1108 -> push_revealed_internal), so the loop is the
                 * faithful shape; `revealed_cost_card_meta` has no C member and its
                 * only C-side reader would be `remove_revealed_cost_card`, which is
                 * E5/E6 and out of scope, so the ids alone are recorded here. */
                if (g->n_revealed_cost_cards < RB_MAX_ZONE)
                    g->revealed_cost_cards[g->n_revealed_cost_cards++] = card_ids[i];
            }
            if (effect_uses_selected) {
                /* `selected_cards` is `int[RB_MAX_RECENTLY_MOVED]` (8),
                 * rabuka.h:1648 -- NOT RB_MAX_ZONE. The old clamp used
                 * RB_MAX_ZONE (512) and so wrote up to 512 ints into an
                 * 8-int field, smashing 2016 bytes of GameState past
                 * `selected_cards` (`n_selected_cards`, `batch_movements`,
                 * `position_change_events`, ...) whenever a mandatory reveal
                 * cost had >= 9 matching cards. Rust keeps this relay in a
                 * SmallVec<[i16;8]> inline capacity (mod.rs `selected_cards`),
                 * so 8 is the faithful inline bound; the relay is a
                 * recently-moved-style list, not a zone-sized one. */
                int n_copy = n_ids < RB_MAX_RECENTLY_MOVED ? n_ids
                                                           : RB_MAX_RECENTLY_MOVED;
                g->n_selected_cards = 0;
                for (int i = 0; i < n_copy; i++)
                    g->selected_cards[i] = card_ids[i];
                g->n_selected_cards = n_copy;
            }
            return 1;
        }

        RbChoice *pending = &g->queue.pending;
        memset(pending, 0, sizeof(*pending));
        pending->kind = RB_CHOICE_SELECT_CARD;
        strncpy(pending->zone, source, sizeof(pending->zone) - 1);
        pending->count = has_explicit_count ? explicit_count : 0;
        pending->allow_skip = 1;
        pending->route = RB_ROUTE_SELECT_CARDS;
        /* handlers.rs:2038 `.is_reveal(true)` — this flag is what routes the
           answer to handle_reveal_selection (choice.rs:981). A queue-backed
           resolution has an entry so rb_entry_effect(g) locates the consuming
           effect; the queue-less inline debut path has no entry, and there the
           cost-reveal answer arm is the only one that can publish
           selected_cards. Keep the flag only where the reveal handler can see
           its effect. When the cost carries printed `cost_values` (handlers.rs
           :1289-1314) the answer must go through the cost-reveal arm, which is
           the one that rejects cards outside those values; route those there
           by leaving is_reveal clear. */
        pending->is_reveal = ((!optional || g->queue.n_entries > 0) && nvals == 0) ? 1 : 0;
        snprintf(pending->target_player_id, sizeof(pending->target_player_id), "%s", target);
        strncpy(pending->description, "Select cards to reveal from hand",
                sizeof(pending->description) - 1);
        if (card_type && *card_type)
            strncpy(pending->card_type, card_type, sizeof(pending->card_type) - 1);
        const char *group_names_cost = rbe_group_names_str(cost);
        if (group_names_cost && *group_names_cost)
            strncpy(pending->filter_group, group_names_cost, sizeof(pending->filter_group) - 1);
        /* handlers.rs:1306 -- the printed 「コスト10か20」 values ride the choice
           so the answer side can reject anything else. */
        pending->n_cost_values = 0;
        for (int i = 0; i < nvals && pending->n_cost_values < 16; i++)
            pending->cost_values[pending->n_cost_values++] = vals[i];
        g->queue.has_pending = 1;
        cost_publish_pending(g, actor);
        return 1;
    }

    /* Rule 5.10: placing an energy card under a member moves it into that
       member's area and stacks it beneath the member (5.10.1 / 4.5.5). */
    /* PlaceEnergyUnderMember */
    if (cost_is_place_energy_under_member(cost)) {
        return execute_place_energy_under_member_non_optional(g, actor, cost);
    }

    /* Custom with UnderMember destination */
    if (cost_is_custom_under_member(cost)) {
        return execute_place_energy_under_member_non_optional(g, actor, cost);
    }

    return 1;
}

static int pay_cost_inner(GameState *g, int actor, const AbilityEffect *cost) {
    return pay_cost_inner_from(g, actor, cost, -1);
}

/* Rust ability/choice/mod.rs:189-198 finish_sequential_cost, called by
   finalize_choice (:284-286) BEFORE the entry is marked cost_paid. When a
   SequentialCost yielded mid-payment, pay the outstanding sub-costs from the
   cursor; a sub-cost that opens its own prompt re-arms the cursor. */
int rb_finish_sequential_cost(GameState *g) {
    if (!g || !g->cost_tx.seq_resume) return 0;
    AbilityEffect *cost = g->cost_tx.seq_resume;
    int idx = g->cost_tx.seq_index;
    g->cost_tx.seq_resume = NULL;
    g->cost_tx.seq_index = 0;
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[FINISH_SEQ_COST] idx=%d n=%d\n", idx, cost->n_child);
    int actor = rb_resolve_master_id(g);
    if (actor < 0 || actor > 1) actor = g->active;
    if (actor < 0 || actor > 1) actor = 0;
    pay_cost_inner_from(g, actor, cost, idx);
    rb_effect_free(cost);
    return 1;
}

/* ── Public: rb_pay_cost ── */
/* Depth of cost payment. The move resolver consults this because Rust pays a
   HAND cost by ALWAYS opening a SelectCard (cost/handlers.rs:1154-1172 builds
   the choice unconditionally, no exact-count shortcut), while the shared take
   classifies a 2-of-2 hand discard as Exact and would discard silently. */
int rb_in_cost_payment(GameState *g) {
    return g && g->cost_tx.depth > 0;
}
/* Rule 9.4.2: paying a cost means executing the actions it names; Rule
   9.4.2.2: several actions are executed in the order the text gives them. */
int rb_pay_cost(GameState *g, int actor, const AbilityEffect *cost) {
    if (!cost) return 1;
    g->cost_tx.optional_skipped = 0;
    g->cost_tx.depth++;
    int result = pay_cost_inner(g, actor, cost);
    g->cost_tx.depth--;
    if (result && !g->queue.has_pending) {
        const char *pp = player_prefix(g, g->activating_card);
        const char *act_name = "";
        if (g->activating_card >= 0) act_name = rb_card_string((uint16_t)g->activating_card);
        const char *cost_desc = cost->text ? cost->text : "";
        char logbuf[256];
        snprintf(logbuf, sizeof(logbuf), "%s %s: [cost] %s", pp,
                 act_name[0] ? act_name : "", cost_desc);
        rb_log_push_verdict(logbuf, "cost", 1);
    }
    return result;
}

/* ── Public: rb_validate_cost ── */
int rb_validate_cost(const GameState *g, int actor, const AbilityEffect *cost) {
    return validate_cost(g, actor, cost);
}

/* ── Public: rb_validate_mandatory_cost (handlers.rs:281-309) ─────────────────
   The offer/activation twin of rb_validate_cost. `activating_card` is the card
   under consideration, NOT g->activating_card — see the note above. */
int rb_validate_mandatory_cost(const GameState *g, int actor,
                               const AbilityEffect *cost, int activating_card) {
    if (activating_card < 0) activating_card = RB_ACTIVATING_NONE;
    return validate_mandatory_cost(g, actor, cost, activating_card);
}

/* ── Public: rb_pay_deferred_costs ──
   Mirrors Rust cost.rs:17-25: pay every stored deferred cost in order, then
   clear the list. Returns 0 (and clears the list) if any cost cannot be paid. */
int rb_pay_deferred_costs(GameState *g, int actor, const AbilityEffect *cost) {
    (void)cost;
    if (!g || actor < 0 || actor > 1) return 0;
    int n = g->queue.n_pending_deferred_costs;
    AbilityEffect **deferred = n > 0
        ? (AbilityEffect **)malloc((size_t)n * sizeof(*deferred)) : NULL;
    if (n > 0 && !deferred) return 0;
    for (int i = 0; i < n; i++) {
        deferred[i] = g->queue.pending_deferred_costs[i];
        g->queue.pending_deferred_costs[i] = NULL;
    }
    g->queue.n_pending_deferred_costs = 0;
    /* Republish the batch's host for the duration of the payment — the play
       action that deferred it has already restored g->activating_card, while
       Rust's resolver.rs:1161 window is still open here. */
    int saved_activating = g->activating_card;
    int host = g->cost_tx.deferred_host;
    g->cost_tx.deferred_host = -1;
    if (host >= 0) g->activating_card = host;
    int result = 1;
    for (int i = 0; i < n; i++) {
        if (result && !rb_pay_cost(g, actor, deferred[i])) result = 0;
        rb_effect_free(deferred[i]);
    }
    free(deferred);
    g->activating_card = saved_activating;
    return result;
}

/* ── DELETED: rb_cost_clear_deferred ─────────────────────────────────────────
   This was the port of Rust `AbilityResolver::discard_deferred_costs`
   (engine/src/ability/cost/handlers.rs:35-37). It is deleted because it has no
   live caller on EITHER side of the port:

     - Rust: `discard_deferred_costs` is `pub`, but nothing in engine/src calls
       it. The only other two touches of `awaiting.deferred_costs` are the push
       at handlers.rs:1011 and an inline
       `resolver.awaiting.deferred_costs.clear()` in
       engine/src/ability/compound/conditional_on.rs:209 — the clear is spelled
       out at its one real use site, which is what makes this method dead.
     - C: nothing outside this file referenced rb_cost_clear_deferred, and this
       file's own skip/decline arms never called it either.

   The only remaining reason it existed was a false symmetry with
   pay_deferred_costs (handlers.rs:20), which IS live — engine/src/ability/
   choice.rs:210 and :916 call it, and the C mirrors that at choice.c:702,
   :1501 and :2153.

   include/rabuka.h:2523 still declares it; that prototype is now orphaned and
   should go with this change. Leaving it does not break the link (nothing
   references it), but it advertises a port that no longer exists. */

/* ── cost_entry_route_is_optional ──
   The `is_effect_optional` of handlers.rs:1619
   (`gs.entry_choice_card_no() == Some(ChoiceRoute::OptionalCost)`), read off
   the current ENTRY's `choice_card_no` — which is what Rust reads
   (core/game_state/abilities.rs:2365-2369: `current_entry().choice_card_no`).

   NOT `rb_entry_choice_card_no` (game_state_abilities.c:3154): that one reads
   `g->queue.pending.route` behind a `has_pending` test, a different carrier,
   and rb_handle_optional_cost_payment clears has_pending on the first line of
   both of its arms — so through that accessor the test is constant-false here
   and the arm it gates could never run. The entry field is the field Rust
   reads, and it is exactly what emit_pay_skip_gate (cost.c:353) and the
   any-number energy prompt (cost.c:1154) stamp. Entries are zero-initialised
   (ability_queue.c:219/251) and RB_ROUTE_NONE is 0, so an entry that never
   opened a pay/skip gate reports NONE and cannot match. */
static int cost_entry_route_is_optional(const GameState *g) {
    if (!g) return 0;
    if (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    return g->queue.entries[g->queue.cur].choice_card_no == RB_ROUTE_OPTIONAL_COST;
}

/* ── Public: rb_cost_set_pending_energy_payment ──
   Rust records the amount of an optional pay_energy when its gate is EMITTED
   (`self.awaiting.energy_payment = Some(count)`, effects/energy.rs:589) and
   settles it on the ANSWER in settle_optional_energy_prepayment
   (cost/handlers.rs:2193-2215: pay when active >= count, otherwise cancel).
   The C keeps the same latch in s_pending_energy_payment, but it is file-local
   and nothing outside this file could write it, so an EFFECT-level optional
   pay_energy (h_pay_energy, effects/misc.c) opened its gate, the player said
   yes, and no energy was ever tapped. This setter is that writer; the reader
   is the prepayment block at the top of the pay arm below. */
void rb_cost_set_pending_energy_payment(GameState *g, int count) {
    if (g) g->cost_tx.pending_energy_payment = count > 0 ? count : 0;
}

/* ── Public: rb_handle_optional_cost_payment ──
   Wrapper: the parked clone is ONE answer's keepalive (see s_cost_parked), so
   it is taken out of the static for the duration of this answer and released
   afterwards. Left in place it leaked into the NEXT optional gate: measured in
   parity_cost_and_effect, H1 read a stale move_cards cost from an earlier case
   and sacrificed a member that was never part of its cost (score +1 then went
   to the wrong card). */
static int handle_optional_cost_payment_body(GameState *g, int actor,
                                             const AbilityEffect *cost, int pay);
int rb_handle_optional_cost_payment(GameState *g, int actor, const AbilityEffect *cost, int pay) {
    AbilityEffect *parked = NULL;
    if (g && g->cost_tx.parked && !g->cost_tx.choice_armed) {
        parked = g->cost_tx.parked;
        g->cost_tx.parked = NULL;
    }
    int rv = handle_optional_cost_payment_body(g, actor, cost ? cost : parked, pay);
    if (parked) rb_effect_free(parked);
    return rv;
}

static int handle_optional_cost_payment_body(GameState *g, int actor, const AbilityEffect *cost, int pay) {
    g->n_last_cost_waited_members = 0;

    if (!pay) {
        /* ── SKIP path ── */
        /* Rule 9.4.2.2 (Rust skip_optional_cost, handlers.rs:2162-2167): a
           skipped optional cost drops its deferred binary sub-costs. */
        /* handlers.rs:1373-1394 — cost_paid=true, optional_cost_result=false,
           effect_started=false: the POST_COST optional_cost_skip_gate stops the
           resolution, so the ability's effect never starts. */
        g->cost_tx.optional_skipped = 1;
        g->queue.has_pending = 0;
        g->cost_tx.pending_energy_payment = 0;
        /* Fallback latch for a resolution with no queue entry (inline path). */
        g->queue.last_optional_cost_result = 2;   /* declined */
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            g->queue.entries[g->queue.cur].cost_paid = 1;
            g->queue.entries[g->queue.cur].optional_cost_result = 0;
        }
        /* Execute the alternative effect ("unless you pay") immediately.
           In the C port pending_actions is a counter only (no effect-pointer
           array), so we execute the alternative directly rather than enqueuing
           it for the drain loop to find. */
        if (cost && cost->alternative_effect) {
            rb_execute_effect_ex(g, actor, (AbilityEffect *)cost->alternative_effect,
                                 g->activating_card);
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].effect_started = 1;
        }
        /* handlers.rs:1416-1420 REPLACES the batch with `vec![alt_effect]`, or
           clears it when the cost carries no alternative; :1422 then resumes. The
           alternative is executed directly above exactly as Rust's resume would run
           it out of the batch, so what remains to do here is the REPLACE — the batch
           becomes empty — which is cost_drop_pending_actions, not the old
           take-and-execute loop. */
        cost_drop_pending_actions(g);
        return cost_arm_resume(g);
    }

    /* ── PAY path ── */
    g->cost_tx.optional_skipped = 0;
    g->queue.has_pending = 0;

    /* Pending energy payment from any_number select */
    /* Rule 5.9 / Rule 9.4.2.3: the prepaid energy is waited only when the
       whole amount is still active; otherwise the cost settles as declined. */
    int pending_ep = g->cost_tx.pending_energy_payment;
    g->cost_tx.pending_energy_payment = 0;
    if (pending_ep > 0) {
        int ep = pending_ep;
        RbPlayer *P = &g->p[actor];
        if (rb_energy_active_count(P) >= ep)
            rb_energy_pay(P, ep);
        else {
            /* handlers.rs:1404-1409 — the pending energy could not be tapped,
               so the cost is effectively declined: no prompt of its own is
               opened and the resolution stops at the skip gate. */
            g->cost_tx.optional_skipped = 1;
            /* handlers.rs:1433-1437: cancel_remaining_commands is raised and the
               tail is CLEARED (not executed), so the resume that follows finds
               nothing to run. The old body zeroed `pending_actions_n` by hand,
               which orphaned the batch's owned deep clones — ability_queue.c's
               ownership contract (ability_queue.c:18-45) admits exactly three
               release paths and a raw field write is none of them. */
            cost_drop_pending_actions(g);
            { RbResolverState *cr = rb_cur_resolver(g); if (cr) cr->in_flight.cancel_remaining_commands = 1; }
            return cost_arm_resume(g);
        }
    }

    /* `cost` is the entry's OWN cost: choice.c:3831 passes rb_entry_cost(g), so
       it is Rust's `gs.entry_cost().cloned()` at handlers.rs:1482. Every block
       below is guarded on it, exactly as `if let Some(cost) = ...` is. */

    /* handlers.rs:1440-1441 — both flags are read BEFORE the entry is stamped
       at :1462-1471, and the second one decides whether that stamping is
       allowed to stand. */
    int has_pending = rb_queue_has_pending_actions(g);
    int has_cost = (rb_entry_cost(g) != NULL);
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        fprintf(stderr, "[OPT_PAY] has_pending=%d has_cost=%d action=%s src=%s dst=%s cur=%d n=%d card=%d act=%d gate_energy=%d\n",
                has_pending, has_cost, cost && rb_effect_action_str(cost) ? rb_effect_action_str(cost) : "(null)",
                cost && rb_effect_source_str(cost) ? rb_effect_source_str(cost) : "",
                cost && rb_effect_dest_str(cost) ? rb_effect_dest_str(cost) : "",
                g->queue.cur, g->queue.n_entries,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].card_id : -1,
                g->activating_card,
                cost ? eff_energy_count(cost, -1) : -1);
    if (rb_debug_enabled("RB_STATE_DEBUG") && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        fprintf(stderr, "[OPT_PAY_ENTRY] card_id=%d ab_idx=%d started=%d paid=%d optres=%d\n",
                g->queue.entries[g->queue.cur].card_id,
                g->queue.entries[g->queue.cur].ability_idx,
                g->queue.entries[g->queue.cur].effect_started,
                g->queue.entries[g->queue.cur].cost_paid,
                g->queue.entries[g->queue.cur].optional_cost_result);

    /* handlers.rs:1462-1471 — the pay answer stamps the entry DECIDED. Before
       this the C stamped cost_paid / optional_cost_result only inside the
       move_cards accept arm, so an energy gate and a change_state gate — the
       other two shapes emit_pay_skip_gate is opened for — left the entry
       un-paid after the player said yes: cost_paid stayed 0 (so the
       POST_COST gates still considered the cost outstanding) and
       optional_cost_result stayed at its zero-init 0, which is Rust's
       Some(false) — i.e. the C reported a DECLINE for a payment.

       Rust also resets optional_cost_result to None and re-arms the effect for
       the `!has_cost && is_gated_effect_move` shape (an optional gate opened by
       the EFFECT, not by a cost). That re-arm is NOT reproduced here: the C's
       `decided` test for the shared gate is `g->queue.resume_mode == RB_RESUME_KEEP_SHUFFLE`
       (move_missing.c:379), a C-only carrier that the choice-resume tail
       clears, so there is nowhere in cost.c to leave a durable "already
       decided" mark. Setting effect_started = 0 without one would re-open the
       very gate the player just answered. See the KEEP-REPORT note. */
    g->queue.last_optional_cost_result = 1;   /* paid (inline-path fallback) */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        g->queue.entries[g->queue.cur].cost_paid = 1;
        g->queue.entries[g->queue.cur].optional_cost_result = 1;
    }
    /* handlers.rs:1476-1478 — a payment is recorded only when a cost was
       actually paid. rb_record_cost_paid (core/modifiers.c, game_state/
       mod.rs:404-414) had NO writer tree-wide; this is Rust call site #2 of
       the five (handlers.rs:1389 is accept_optional_move_cost, below). */
    if (has_cost) rb_record_cost_paid(g);

    /* handlers.rs:1479-1481 — the parked tail SHORT-CIRCUITS the whole
       entry-cost block. `has_pending` is read at :1440, before the entry is
       stamped at :1462-1471, and the arm at :1479 returns
       `self.resume_pending_actions(gs)` without ever reaching
       `if let Some(cost) = gs.entry_cost().cloned()` at :1482. So when the
       entry already owns a parked batch, answering "pay" does NOT tap the
       gate's energy, does NOT put the member to wait, does NOT re-enter
       pay_cost_move_cards for the gated stage/energy source, and does NOT walk
       the sequential sub-costs — the batch is the only thing that runs.

       The C had no such test and fell straight through into all four, so a
       pay answer on a queued entry re-charged the cost the gate had already
       been opened for and re-entered the move it was about to accept.

       `cost_arm_resume` is the C's spelling of the returned resume: per
       cost_arm_resume above it does NOT execute the tail, because on this
       call path the C's single execution point, rb_resolver_continue_siblings
       (choice.c:4361), has still not run when this function returns. The batch
       stays parked for it, exactly as it would for the two arms at the bottom
       of this function. Re-adding an execution here is the double-count that
       two previous agents measured as a regression. */
    if (has_pending) return cost_arm_resume(g);

    if (cost) {
        /* handlers.rs:1483-1490 — answering "pay" taps the gated cost's energy.
           The gate is only ever opened when the printed amount is affordable
           (handlers.rs:1150-1160 auto-skips otherwise), so an unaffordable
           re-entry leaves the energy untouched rather than partially paying. */
        int gate_energy = eff_energy_count(cost, 0);
        if (gate_energy > 0) {
            const char *tgt = cost->target ? cost->target : "self";
            int tp = rb_resolve_target_player(g, tgt);
            int tpl = (tp >= 0) ? tp : actor;
            if (rb_energy_active_count(&g->p[tpl]) >= gate_energy)
                rb_energy_pay(&g->p[tpl], gate_energy);
        }

        /* handlers.rs:1491-1576 — the change_state cost's own payment. This
           block was ABSENT, and its absence was not inert: the only gate
           pay_cost_change_state opens is this one (cost.c:968-978), so a
           「○○を1人ウェイトにしてもよい」 cost opened its pay/skip prompt and
           then, on "pay", did nothing at all — the member was never put to
           wait, the wait was never recorded in last_cost_waited_members, and
           the 「これによりウェイト状態になった」 gains that read that list
           (effects/ability_ops.rs:127-129) had nothing to bind to. */
        const char *cs_state = rbe_state_change_str(cost);
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            fprintf(stderr, "[OPT_WAIT] cs_state='%s' self_cost=%d activating=%d\n",
                    cs_state ? cs_state : "-", eff_bool(cost, "self_cost", 0),
                    g->activating_card);
        if (cs_state && !strcmp(cs_state, "wait")) {
            if (eff_bool(cost, "self_cost", 0)) {
                /* handlers.rs:1492-1514 — Q159: the member must be on stage;
                   Q137 / Rule 1.3.2.1: an already-waited member is left alone
                   (the act itself does not happen, so no error either). */
                int self_id = g->activating_card;
                int on_stage = 0;
                if (self_id >= 0) {
                    for (int s = 0; s < RB_STAGE_SIZE; s++)
                        if (g->p[actor].stage[s] == self_id) { on_stage = 1; break; }
                }
                if (on_stage) {
                    const char *ori = rb_mods_get_orientation(&g->mods, self_id);
                    if (!ori || strcmp(ori, "wait") != 0)
                        rb_set_orientation(g, self_id, "wait");
                } else {
                    /* activating_card is not trustworthy on the continuation
                       (measured [OPT_WAIT] activating=0 -- not a real card),
                       so resolve the self-wait candidates rather than
                       returning the "not on stage" error for a member that IS
                       on stage. */
                    int pos[RB_STAGE_SIZE];
                    int n2 = get_change_state_candidates(g, actor, "self", NULL, NULL,
                                                         0, 0, 0, "active", pos,
                                                         RB_STAGE_SIZE);
                    for (int i = 0; i < n2; i++) {
                        rb_set_orientation(g, pos[i], "wait");
                        if (g->n_last_cost_waited_members < RB_MAX_ZONE)
                            g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                                (int16_t)pos[i];
                    }
                }
            } else {
                /* handlers.rs:1515-1537 — Q183: always your OWN stage. */
                const char *tgt = cost->target ? cost->target : "self";
                int tp = rb_resolve_target_player(g, tgt);
                int tpl = (tp >= 0) ? tp : actor;
                int ccount = rb_effect_count_or(cost, 1);
                int exclude_self = eff_bool(cost, "exclude_self", 0);
                const char *c_card_type = cost_card_type_any(cost);
                const char *c_groups = rbe_group_names_str(cost);
                int pos[RB_STAGE_SIZE];
                int n = get_change_state_candidates(g, tpl, tgt, c_card_type,
                                                    c_groups, exclude_self,
                                                    0, 0, "active", pos,
                                                    RB_STAGE_SIZE);
                /* Q137 / Rule 1.3.2.1: no ACTIVE member to wait — the cost
                   cannot be paid. */
                if (n == 0) return 0;
                if (n <= ccount) {
                    /* handlers.rs:1539-1547 */
                    for (int i = 0; i < n; i++) {
                        rb_set_orientation(g, pos[i], "wait");
                        if (g->n_last_cost_waited_members < RB_MAX_ZONE)
                            g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                                (int16_t)pos[i];
                    }
                } else {
                    /* handlers.rs:1548-1574 — ask which member(s) to wait. */
                    RbChoice *pending = &g->queue.pending;
                    memset(pending, 0, sizeof(*pending));
                    pending->kind = RB_CHOICE_SELECT_CARD;
                    strncpy(pending->zone, "stage", sizeof(pending->zone) - 1);
                    pending->count = ccount;
                    pending->allow_skip = 0;
                    pending->route = RB_ROUTE_SELECT_CARDS;
                    snprintf(pending->description, sizeof(pending->description),
                             "Select %d stage member(s) to %s", ccount, cs_state);
                    snprintf(pending->description_ja, sizeof(pending->description_ja),
                             "ステージのメンバーを%d人を%sにする", ccount,
                             rb_desc_state_verb_ja(cs_state));
                    if (c_card_type && *c_card_type)
                        strncpy(pending->card_type, c_card_type,
                                sizeof(pending->card_type) - 1);
                    if (c_groups && *c_groups)
                        strncpy(pending->filter_group, c_groups,
                                sizeof(pending->filter_group) - 1);
                    snprintf(pending->target_player_id,
                             sizeof(pending->target_player_id), "p%d", tpl + 1);
                    g->queue.has_pending = 1;
                    g->cost_tx.stage_select_intent = 1;
                    cost_publish_pending(g, actor);
                    return 1;
                }
            }
        }

        /* handlers.rs:1577-1590 / accept_optional_move_cost (:1377-1391) —
           「メンバーを控え室に置いてもよい：…」 and 「エネルギー置き場にある
           エネルギー1枚をエネルギーデッキに置いてもよい：…」. The player
           accepted, so the move runs with optionality stripped, or it loops
           back to the same gate. Optionality is stripped, cost_paid /
           optional_cost_result are stamped, and the payment is RECORDED
           (handlers.rs:1389). */
        if (rb_effect_action_str(cost) && rb_effect_action_type(cost) == RB_ACTION_MOVE_CARDS) {
            /* handlers.rs:2101-2115 accept_optional_move_cost is the general
               arm: it clones the cost, strips optionality and calls
               pay_cost_move_cards for EVERY move shape. The C restricted it to
               stage and energy->energy_deck, so a paid 「控え室の…2枚をデッキ
               の下に置いてもよい」 moved nothing (parity_sequential D1: "the two
               cost members moved in (got 0 expected 2)") while still marking
               the cost paid and letting the gated reward run. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_COPY(AbilityEffect, committed_heap, cost);
            if (!committed_heap) return 0;
#define committed (*committed_heap)
#else
            AbilityEffect committed = *cost;
#endif
            committed.is_optional = 0;
            /* The extra_kv "optional" is a SECOND spelling h_pay_energy reads
               (effects/misc.c); point it at a false literal if present, so the
               committed payment cannot re-open the gate it just answered. */
            static const char k_false[] = "false";
            { int opt_slot = rb_effect_extra_slot(&committed, "optional");
              if (opt_slot >= 0) rb_effect_set_extra_value_borrowed(&committed, opt_slot, k_false); }
            if (!pay_cost_move_cards(g, actor, &committed)) return 0;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                g->queue.entries[g->queue.cur].cost_paid = 1;
                g->queue.entries[g->queue.cur].optional_cost_result = 1;
            }
            rb_record_cost_paid(g);
            return 1;
#ifdef RB_PROFILE_TIGHT
#undef committed
#endif
        }

        /* handlers.rs:1592-1607 — sequential_cost sub-costs, paid after the
           user confirmed. */
        if (cost_is_sequential(cost)) {
            for (int i = 0; i < cost->n_child; i++) {
                const AbilityEffect *sub = cost->child[i];
                const char *sc = sub ? rbe_state_change_str(sub) : NULL;
                if (sub && sc && !strcmp(sc, "wait") && eff_bool(sub, "self_cost", 0)) {
                    int self_id = g->activating_card;
                    if (self_id >= 0)
                        rb_set_orientation(g, self_id, "wait");
                } else if (!rb_pay_cost(g, actor, sub)) {
                    /* handlers.rs:1600-1602 — a sub-cost that cannot be paid is
                       logged and stepped over; the loop continues. */
                }
                if (g->queue.has_pending) return 1;
            }
        }

        /* handlers.rs:1614-1616 */
        if (rb_effect_action_str(cost) && rb_effect_action_type(cost) == RB_ACTION_PLACE_ENERGY_UNDER_MEMBER) {
            execute_place_energy_under_member_non_optional(g, actor, cost);
        }
    }

    /* ── After all costs paid: run the entry's effect ── */
    g->queue.has_pending = 0;
    int effect_started = 0;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        effect_started = g->queue.entries[g->queue.cur].effect_started;

    /* ONE owned copy for cost AND effect. rb_entry_cost / rb_entry_effect are
       ring-backed: their pointer stays valid for only a few further entry
       accessor calls, and rb_execute_effect_ex re-enters those accessors.
       MEASURED on PL!-pb1-003-R (parity_wait_activation, the paid self-wait):
       the pointer handed to rb_execute_effect_ex read back as the COST --
       member_card, self_cost=true -- instead of the energy-activation effect,
       so the payoff never ran. rb_entry_ability_copy is the documented
       preferred, alias-free shape (game_state_abilities.c:1912-1915). */
    Ability entry_ab;
    memset(&entry_ab, 0, sizeof(entry_ab));
    int have_entry_ab = rb_entry_ability_copy(g, &entry_ab);
    const AbilityEffect *entry_cost = have_entry_ab ? entry_ab.cost : NULL;
    if (entry_cost && !effect_started) {
        const AbilityEffect *entry_eff = entry_ab.effect;
        if (entry_eff) {
            if (rb_effect_action_str(entry_eff) && rb_effect_action_type(entry_eff) == RB_ACTION_PLACE_ENERGY_UNDER_MEMBER) {
                execute_place_energy_under_member_non_optional(g, actor, entry_eff);
            } else if (rb_effect_action_str(entry_eff)) {
                /* Rust keeps `gs.activating_card = Some(card_id)` published for
                   the WHOLE resolution (resolver.rs:1317, cleared only at
                   finish_ability_resolution), so the effect that follows a paid
                   cost still resolves against the ability's card. The C
                   restores the field when the activation frame unwinds, so on
                   this resumed path it can read -1; fall back to the entry's
                   own card, which is the same value (queue.rs current_entry). */
                int host = g->activating_card;
                if (host < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    host = g->queue.entries[g->queue.cur].card_id;
                rb_execute_effect_ex(g, actor, (AbilityEffect *)entry_eff, host);
            }
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].effect_started = 1;
        }
    } else if (rb_queue_has_pending_actions(g)) {
        /* handlers.rs:1655-1658 — Rust resumes here. The batch must still be
           parked when this arm returns, because rb_resolver_continue_siblings is
           the C's single consumer of it and runs on the way back out (choice.c:4927).
           See cost_arm_resume. */
        cost_arm_resume(g);
    } else if (cost_entry_route_is_optional(g)) {
        /* handlers.rs:1659-1662 — the THIRD arm of that if/else-if chain, and
           the C had no counterpart for it at all. `is_effect_optional` is
           read at :1619, BEFORE the chain:
           `let is_effect_optional = gs.entry_choice_card_no() ==
                                   Some(ChoiceRoute::OptionalCost);`
           — i.e. the pay/skip gate this answer closes, which emit_pay_skip_gate
           stamps onto the entry as RB_ROUTE_OPTIONAL_COST (cost.c:353), as
           does the any-number energy prompt at cost.c:1154.

           The arm is reachable exactly when the entry has NO cost of its own
           (so the first arm cannot fire), the effect has not started, and no
           batch is parked: the pay/skip gate was opened by the EFFECT, not by
           a cost, and the C's previous shape dropped the answer on the floor.
           Rust runs the effect through
           execute_place_energy_under_member_non_optional — the same
           non-optional call the two arms above use, which is what keeps an
           optional place-energy effect from re-opening this very gate. */
        const AbilityEffect *entry_eff = entry_ab.effect;
        if (entry_eff)
            execute_place_energy_under_member_non_optional(g, actor, entry_eff);
    }
    /* The effect executed above may have stalled on a prompt with a parked
       continuation pointing INTO this locally decoded tree (compound.c:634
       parks queue.resume_parent = the sequential being walked). Rust keeps the
       tree alive for the resolution (Arc effect_steps + owned pending actions);
       the C's owner for that lifetime is the keepalive. Hand the decode over
       instead of freeing it, exactly like ability_queue.c:1982 does for the
       drain's own tree; with both keepalive slots taken, leak it rather than
       leave the continuation dangling (the documented bounded-leak shape). */
    if (rb_has_pending_choice(g)) {
        if (!g->cont_keepalive_valid) {
            g->cont_keepalive = entry_ab;
            g->cont_keepalive_valid = 1;
            memset(&entry_ab, 0, sizeof(entry_ab));
        } else {
            memset(&entry_ab, 0, sizeof(entry_ab));
        }
    }
    rb_free_ability(&entry_ab);
    return 1;
}

/* ── Public: rb_handle_pay_cost_all_discard ── */
int rb_handle_pay_cost_all_discard(GameState *g, int actor, const char *selected) {
    if (!g) return 0;
    int accepted = selected && strcmp(selected, "skip_optional_cost") && strcmp(selected, "0");
    g->cost_tx.optional_skipped = accepted ? 0 : 1;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        g->queue.entries[g->queue.cur].cost_paid = 1;
        g->queue.entries[g->queue.cur].optional_cost_result = accepted ? 1 : 0;
    }
    g->queue.has_pending = 0;

    if (accepted) {
        /* Pass the entry's cost so movement events carry the correct source zone */
        const AbilityEffect *entry_cost = rb_entry_cost(g);
        rb_effect_pay_cost_all_discard(g, actor, entry_cost);
        rb_recalc_constants(g);
    }

    /* After cost settled, run the entry's effect if the cost was paid
       and the effect has not yet started */
    int effect_started = 0;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        effect_started = g->queue.entries[g->queue.cur].effect_started;

    const AbilityEffect *entry_cost = rb_entry_cost(g);
    if (accepted && entry_cost && !effect_started) {
        const AbilityEffect *entry_eff = rb_entry_effect(g);
        if (entry_eff) {
            if (rb_effect_action_str(entry_eff) && rb_effect_action_type(entry_eff) == RB_ACTION_PLACE_ENERGY_UNDER_MEMBER) {
                execute_place_energy_under_member_non_optional(g, actor, entry_eff);
            } else if (rb_effect_action_str(entry_eff)) {
                /* Rust keeps `gs.activating_card = Some(card_id)` published for
                   the WHOLE resolution (resolver.rs:1317, cleared only at
                   finish_ability_resolution), so the effect that follows a paid
                   cost still resolves against the ability's card. The C
                   restores the field when the activation frame unwinds, so on
                   this resumed path it can read -1; fall back to the entry's
                   own card, which is the same value (queue.rs current_entry). */
                int host = g->activating_card;
                if (host < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    host = g->queue.entries[g->queue.cur].card_id;
                rb_execute_effect_ex(g, actor, (AbilityEffect *)entry_eff, host);
            }
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].effect_started = 1;
        }
    } else if (accepted && rb_queue_has_pending_actions(g)) {
        /* handlers.rs:1731-1738 — same single-consumer situation as the pay arm of
           rb_handle_optional_cost_payment. choice.c:4821 calls
           rb_resolver_continue_siblings on the very next line of the answer path,
           so the batch stays parked. See cost_arm_resume. */
        cost_arm_resume(g);
    }
    return 1;
}

/* ── DEAD TOMBSTONE (2026-10-04). `rb_cost_has_skip_prompt` — DEAD-CORRECT.
 *
 * Adjudication: engine_c_wip/CENSUS_dupes2.md §9 row 5. Rust item
 * `has_skip_prompt`, engine/src/ability/cost/handlers.rs:45-51.
 *
 *   Rust: match cost.action {
 *           ActionType::PayEnergy   => !cost.any_number_any().unwrap_or(false),
 *           ActionType::ChangeState => cost.self_cost_any() == Some(true),
 *           _                        => false,
 *         }
 *
 * This body is `return has_skip_prompt(cost);` — a one-line forwarder to the
 * file-local static at cost.c:292, which is itself a faithful port of that Rust
 * match. So there are two names for one predicate and no divergence to fix: the
 * exported name is dead, the file-local one is LIVE with two call sites
 * (cost.c:1647 and :1650, inside the compound-cost sibling scan that mirrors
 * handlers.rs:1005/:1007).
 *
 * Reachability, re-measured on this tree at the moment of landing: the name
 * occurs at this definition and nowhere else in src/ or tests/. include/rabuka.h
 * does not declare it.
 *
 * KEPT, not deleted: deleting it would remove a header-visible spelling of a
 * live Rust predicate and change nothing else. Do not wire it, and do not
 * re-adjudicate it.
 *
 * ── DELETED 2026-10-05. The definition below was removed together with its
 * include/rabuka.h declaration in the same edit. MEASURED 0 references outside
 * cost.c with `bash tools/zz_refs.sh rb_cost_has_skip_prompt`, and 0 in Rust
 * beyond the file-private `has_skip_prompt` at handlers.rs:45, which the C keeps
 * as a static with two live call sites (cost.c:1684 and :1687). Removing the
 * exported spelling loses nothing; removing it alone would have left a
 * documented API whose definition is gone, i.e. a link error. */

/* ── Public: rb_pay_cost_change_state ──
 *
 * NOT a dead wrapper, unlike its three siblings removed in the same change.
 * MEASURED 2026-10-05 with `bash tools/zz_refs.sh`: this name has THREE live
 * external callers, tests/test_parity_conc_cost_card.c:296, :331 and :349
 * (the non-"wait" no-op, the mandatory wait, and the no-candidate refusal).
 * Those three tests name handlers.rs:936-949 as their oracle, so the exported
 * spelling is the only way they can reach the port of that arm. Deleting the
 * definition would have turned them into link errors.
 *
 * Its two dropped arguments are NOT Rust's: Rust's handlers.rs:858
 * `pay_cost_change_state(&mut self, gs, cost)` takes neither host_cid nor
 * is_activation, and this wrapper discards both. */
int rb_pay_cost_change_state(GameState *g, int actor, const AbilityEffect *cost,
                             int host_cid, int is_activation) {
    if (!g || !cost) return 0;
    (void)host_cid;
    (void)is_activation;
    return pay_cost_change_state(g, actor, cost);
}

/* ════════════════════════════════════════════════════════════════════
   Play-cost reduction (mirrors engine/src/ability/util.rs
   compute_play_cost / calculate_play_cost_reduction / scan_abilities_for_
   cost_reduction / per_unit_cost_reduction / play_cost_reduction_matches).
   ════════════════════════════════════════════════════════════════════ */

/* Rule 9.6.2.3.2: cost-modifying effects are applied on top of the printed
   cost to determine the total cost of playing the card (multiple reductions
   may be applied in any order). */

static int cr_eff_int(const AbilityEffect *e, const char *k, int dflt) {
    const char *v = rb_effect_extra(e, k);
    if (!v || !*v) return dflt;
    return atoi(v);
}

static const AbilityEffect *cr_find_modify_cost(const AbilityEffect *e,
                                                const char *op, const char *loc) {
    if (!e) return NULL;
    if (rb_effect_action_type(e) == RB_ACTION_MODIFY_COST) {
        const char *eop = rbe_operation_str(e);
        const char *eloc = rbe_location_str(e);
        if ((!op || (eop && !strcmp(eop, op))) &&
            (!loc || (eloc && !strcmp(eloc, loc))))
            return e;
    }
    if (rb_effect_action_str(e) && cost_is_sequential(e)) {
        for (int i = 0; i < e->n_child; i++) {
            const AbilityEffect *f = cr_find_modify_cost(e->child[i], op, loc);
            if (f) return f;
        }
    }
    return NULL;
}

/* util/cost.rs:438-443 (`ctx.allows(effect)`) -- the aura's own condition is
   evaluated for the card whose text is being scanned, never skipped. Without
   this a condition-gated self-reduction (PL!N-pb1-008-P＋ 「ウェイト状態の
   『虹ヶ咲』のメンバーがいるかぎり、手札にあるこのメンバーカードのコストは
   2減る」) discounted the play unconditionally: the Q206 negative arm (no
   waited Emma on stage, 15 energy against cost 17) became playable. */
static int cr_condition_allows(const GameState *g, int actor, int host_cid,
                               const AbilityEffect *e) {
    if (!e || !e->condition) return 1;
    return rb_eval_condition_for_host(g, actor, host_cid, e->condition);
}

static int cr_reduction_matches(const GameState *g, int actor,
                                const AbilityEffect *e, int card_id, const Card *card) {
    if (!cr_condition_allows(g, actor, card_id, e)) return 0;
    /* util.rs:193-200 play_cost_reduction_matches — `gn.first()` gates the
       single group name. Whole-CSV compare admitted no card at all. */
    const char *gn = rbe_group_names_str(e);
    if (gn && !card_matches_group_name_first(card_id, gn)) return 0;
    if (rbe_cost_limit_has(e) && card->cost != rbe_cost_limit_int(e)) return 0;
    if (!rb_cost_threshold_met(card, e)) return 0;
    const char *ct = cost_card_type_any(e);
    if (ct && strcmp(ct, "member_card") != 0) return 0;
    const char *af = rbe_ability_filter_str(e);
    if (af && !strcmp(af, "no_ability") && rb_card_num_abilities((uint32_t)card_id) > 0)
        return 0;
    return 1;
}

/* cr_per_unit — mirror of per_unit_any(). The wire encodes `per_unit` as a
   BOOL (engine/src/ability/effect_decoder_gen.rs:89), and the C decoder only
   copies I64-tagged values into the struct field, so the decoded truth lives in
   the extras table. Both are consulted. */
static int cr_per_unit(const AbilityEffect *e) {
    if (!e) return 0;
    if (e->per_unit) return 1;
    return rbe_per_unit_int(e) == 1;
}

static int cr_per_unit_reduction(const AbilityEffect *e, const GameState *g,
                                 int actor, int hand_count) {
    /* Rust util.rs:156-158: per_unit_location_any().or(location_any())
       — NOT per_unit_type, which names the grouping unit (枚 / group_name /
       unit) and is never a zone. */
    const char *pul  = rbe_per_unit_location_str(e);
    const char *loc  = rbe_location_str(e);
    const char *zone = pul ? pul : (loc ? loc : "hand");
    int raw_count;
    char gbuf[128];
    /* util.rs:236-243 per_unit_cost_reduction — the BRANCH test is a presence
       test on the whole list (`group_names_any().is_some()`), but the stage
       scan that follows is filtered by `effect.group_name()` = `.first()`. The
       C passed the joined CSV to the single-token matcher. */
    if (!strcmp(zone, "stage") && rbe_group_names_str(e)) {
        const char *gn = rbe_group_names_str(e);
        const RbPlayer *P = &g->p[actor];
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = P->stage[s];
            if (id != RB_EMPTY_SLOT && rb_card_matches_group_str(id,
                    group_name_first(gn, gbuf, sizeof gbuf))) n++;
        }
        raw_count = n;
    } else {
        raw_count = hand_count;
    }
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count : 1;
    int exclude_self = rbe_exclude_self_int(e) == 1;
    int effective = exclude_self ? (raw_count > 0 ? raw_count - 1 : 0) : raw_count;
    int value = cr_eff_int(e, "value", 1);
    return (effective / per_unit_count) * value;
}

/* cond_get_state — mirror of Condition::get_state(): the literal string of the
   `state` field, or NULL when the condition carries none. */
static const char *cond_get_state(const Condition *c) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, "state"))
            return c->fields[i].v.tag == RB_TAG_STR ? c->fields[i].v.s : NULL;
    return NULL;
}

static int cr_scan_one_effect(int src_card_id, const AbilityEffect *eff, int target_id,
                              const Card *target_card, const GameState *g,
                              int actor, int hand_count, int hand_guard) {
    if (!eff || rb_effect_action_type(eff) != RB_ACTION_MODIFY_COST) return -1;
    const char *op  = rbe_operation_str(eff);
    const char *loc = rbe_location_str(eff);
    if (!(op && !strcmp(op, "subtract"))) return -1;
    if (!(loc && !strcmp(loc, "hand"))) return -1;
    /* util/cost.rs:117-128 self_effect_zone_ok -- a self-targeting effect acts
       only in the zone it names: `self_target_any() == Some(true)` then
       `source_any() == owner_zone`. §2 scans STAGE cards and §3 the SUCCESS
       zone (hand_guard tells them apart), so a 「手札にあるこのメンバーカード」
       self-reduction on either must not discount another card being played.
       Without this, a staged 渡辺 曜 triple discounted an unrelated hand card
       by its whole hand size (parity_cost_discount
       h_on_stage_card_ignores_hand_for_other_card_cost, got 3 expected 0). */
    {
        int self_t = (eff->self_target_field[0] &&
                      !strcmp(eff->self_target_field, "true"));
        if (!eff->self_target_field[0] && rbe_self_target_int(eff) == 1) self_t = 1;
        if (self_t) {
            const char *src = rbe_source_str(eff);
            const char *owner_zone = hand_guard ? "stage" : "success_live_card_zone";
            if (src && strcmp(src, owner_zone)) return -1;
        }
    }
    if (hand_guard && eff->condition) {
        for (uint32_t i = 0; i < eff->condition->n_fields; i++) {
            if (eff->condition->fields[i].key &&
                !strcmp(eff->condition->fields[i].key, "location") &&
                eff->condition->fields[i].v.tag == RB_TAG_STR &&
                eff->condition->fields[i].v.s &&
                !strcmp(eff->condition->fields[i].v.s, "hand"))
                return -1;
        }
    }
    /* util.rs:359-375 — a wait-gated aura only applies while at least one of
       the player's own stage members matching group_names is in the wait
       state. Dropping this branch made wait-gated cost auras permanent. */
    {
        const char *st = cond_get_state(eff->condition);
        if (st && !strcmp(st, "wait")) {
            const char *groups = rbe_group_names_str(eff);
            const RbPlayer *St = &g->p[actor];
            int met = 0;
            for (int s = 0; s < RB_STAGE_SIZE; s++) {
                int id = St->stage[s];
                if (id == RB_EMPTY_SLOT) continue;
                const char *ori = rb_mods_get_orientation((RbMods *)&g->mods, id);
                if (!ori || strcmp(ori, "wait") != 0) continue;
                if (groups && *groups) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_2D(char, buf, 16, 64);
                    if (!buf) continue;
#else
                    char buf[16][64];
#endif
                    int n = split_csv(groups, buf, 16);
                    int any = 0;
                    for (int k = 0; k < n; k++)
                        if (rb_card_matches_group_str(id, buf[k])) { any = 1; break; }
                    if (!any) continue;
                }
                met = 1;
                break;
            }
            if (!met) return -1;
        }
    }
    /* util/cost.rs:438-443 -- the FULL condition, not only the wait-state arm
       above (which stays as the already-measured subset). */
    if (!cr_condition_allows(g, actor, src_card_id, eff)) return -1;
    /* util.rs:477-480 scan_abilities_for_cost_reduction — this twin spells out
       `card_matches_any_group(card_db, target_id, gns)` (util.rs:799), NOT
       `group_name()`. A split-and-accept-any compare, so 「『A』と『B』の」 auras
       reach a card in either group. The joined CSV matched neither. */
    const char *gn = rbe_group_names_str(eff);
    if (gn && !card_matches_any_group(target_id, gn)) return -1;
    if (rbe_cost_limit_has(eff) && target_card->cost != rbe_cost_limit_int(eff)) return -1;
    if (!rb_cost_threshold_met(target_card, eff)) return -1;
    const char *ct = cost_card_type_any(eff);
    if (ct && strcmp(ct, "member_card") != 0) return -1;
    const char *af = rbe_ability_filter_str(eff);
    if (af && !strcmp(af, "no_ability") &&
        rb_card_num_abilities((uint32_t)target_id) > 0)
        return -1;
    if (cr_per_unit(eff)) return cr_per_unit_reduction(eff, g, actor, hand_count);
    return cr_eff_int(eff, "value", 1);
}

static int cr_scan_one_effect_source(int src_card_id, int target_id,
                                     const Card *target_card, const GameState *g,
                                     int actor, int hand_count, int hand_guard);

static int cr_calc_reduction(const GameState *g, int actor, int card_id,
                             const Card *card) {
    int cost_reduction = 0;
    /* util/cost.rs:142 -- `hand_count = player.hand.cards.len()`; the card being
       played is STILL IN HAND at this point (compute_play_cost is called before
       the hand removal, phases.rs:1970). The old `hand.n + 1` reconstructed the
       count for a POST-removal caller that no longer exists, so a per-unit
      「このカード以外の手札1枚につき」 counted one card too many:
       parity_cost_discount i_hand_size_reduces_play_cost_with_zero_floor priced
       20 - 3 = 17 where Rust prices 20 - 2 = 18. */
    int hand_count = g->p[actor].hand.n;
    int n = rb_card_num_abilities((uint32_t)card_id);
    for (int ai = 0; ai < n; ai++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)card_id, ai, &ab)) continue;
        if (ab.effect) {
            const AbilityEffect *mc = cr_find_modify_cost(ab.effect, "subtract", "hand");
            if (mc && cr_reduction_matches(g, actor, mc, card_id, card)) {
                /* util/cost.rs:194-196 -- `ctx.allows(mod_cost)` evaluates the
                   WHOLE condition, not just the field filters. The C only ran
                   cr_reduction_matches, so エマ PL!N-pb1-008-P's
                   「ウェイト状態のエマがいる場合、コスト-2」 applied with no
                   waited member and a 17-cost card was playable on 15 energy
                   (parity_parser_e2e_extra Q206 negative arm). */
                int cond_ok = 1;
                if (mc->condition)
                    cond_ok = rb_eval_condition_for_host(g, actor, card_id,
                                                         mc->condition);
                if (!cond_ok) { rb_free_ability(&ab); continue; }
                if (cr_per_unit(mc))
                    cost_reduction = cr_per_unit_reduction(mc, g, actor, hand_count);
                else {
                    int v = cr_eff_int(mc, "value", 1);
                    if (v > cost_reduction) cost_reduction = v;
                }
            }
        }
        rb_free_ability(&ab);
    }
    {
        const RbPlayer *P = &g->p[actor];
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            int id = P->stage[s];
            if (id == RB_EMPTY_SLOT) continue;
            int r = cr_scan_one_effect_source(id, card_id, card, g, actor,
                                             hand_count, 1);
            if (r >= 0) cost_reduction += r;
        }
    }
    /* util/cost.rs:237-243 -- §3 is scanned ALWAYS ("Always scanned (the old
       `if cost_reduction == 0` gate silently masked a qualifying success-zone
       reduction whenever §1/§2 had found one)"); within the success zone the
       FIRST qualifying effect wins ("この効果は重複しない"). The C kept the
       removed gate. */
    {
        const RbPlayer *P = &g->p[actor];
        for (int i = 0; i < P->success.n; i++) {
            int id = P->success.cards[i];
            int r = cr_scan_one_effect_source(id, card_id, card, g, actor,
                                             hand_count, 0);
            if (r >= 0) { cost_reduction += r; break; }
        }
    }
    return cost_reduction;
}

static int cr_scan_one_effect_source(int src_card_id, int target_id,
                                     const Card *target_card, const GameState *g,
                                     int actor, int hand_count, int hand_guard) {
    int n = rb_card_num_abilities((uint32_t)src_card_id);
    for (int ai = 0; ai < n; ai++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)src_card_id, ai, &ab)) continue;
        int r = -1;
        if (ab.effect)
            r = cr_scan_one_effect(src_card_id, ab.effect, target_id, target_card, g,
                                   actor, hand_count, hand_guard);
        rb_free_ability(&ab);
        if (r >= 0) return r;
    }
    return -1;
}

int rb_compute_play_cost(const GameState *g, int actor, int card_id,
                         int set_override) {
    /* util/cost.rs:334-368 compute_play_cost -- the single source of truth for
       a played card's price:
         effective_base = set-override (when present and != base) or base;
         cost           = effective_base - calculate_play_cost_reduction;
         cost          += constant cost modifier (POSITIVE part only);
       The old body added a hand-rolled success-zone +1 scan -- a duplicate of
       the constant pass, applied even to an IN-HAND card -- and never read the
       constant modifier at all. Q155 is explicit
       (success_zone_stage_cost_deploy_energy_test.rs:36-52): the stage-only +1
       never touches the deploy cost, and an in-hand copy carries no modifier;
       it applies to the STAGED member's cost, where the constant pass records
       it in mods (read by the baton credit, phases.rs:1955-1964). */
    /* Q305 (util/cost.rs:343): a set-override is the cost later reductions
       price against, so it is applied BEFORE the reduction. */
    Card card;
    if (!rb_decode_card_by_index((uint32_t)card_id, &card)) return 0;
    int base_cost = card.cost;
    int mods_set = rb_mods_get_cost_set((RbMods *)&g->mods, card_id);
    int ov = set_override != 0 ? set_override : mods_set;
    int effective_base = (ov != 0 && ov != base_cost) ? ov : base_cost;
    int reduction = cr_calc_reduction(g, actor, card_id, &card);
    int cost = effective_base - reduction;
    if (cost < 0) cost = 0;
    int constant_add = rb_mods_get_cost((RbMods *)&g->mods, card_id) - mods_set;
    if (constant_add > 0) cost += constant_add;
    if (cost > 255) cost = 255;
    rb_free_card(&card);
    return cost;
}

/* ── Bag helpers (kept from existing cost.c) ── */
static void bag_push(RbBag *b, int c) { if (b->n < RB_MAX_ZONE) b->cards[b->n++] = c; }

/* ?? the choice_condition cost's answer side ????????????????????????????????
    Rust: handle_choice_condition (choice/target.rs:498-557) reads the pending
    options off `gs.entry_cost()`, pays the selected branch with `pay_cost`, and
    keeps any sub-choice it created. The C's inline activation path owns no
    entry, so pay_cost_inner parks the choice cost in s_cost_parked and arms
    s_cost_choice_armed; these two functions are the read side. */
int rb_cost_parked_choice_available(GameState *g)
{
    if (!g) return 0;
    const AbilityEffect *p = g->cost_tx.parked;
    return g->cost_tx.choice_armed && p && rb_effect_action_str(p) &&
           rb_effect_action_type(p) == RB_ACTION_CHOICE_CONDITION;
}

int rb_cost_pay_parked_choice(GameState *g, int idx)
{
    if (!g || !rb_cost_parked_choice_available(g)) return 0;
    const AbilityEffect *cost = g->cost_tx.parked;
    if (idx < 0 || idx >= cost->n_child) idx = 0;
    /* The prompt listed only payable branches; map its index back to the
       original branch slot. */
    if (g->cost_tx.n_choice_indices > 0 &&
        idx < g->cost_tx.n_choice_indices &&
        g->cost_tx.choice_indices[idx] >= 0 &&
        g->cost_tx.choice_indices[idx] < cost->n_child)
        idx = g->cost_tx.choice_indices[idx];
    g->cost_tx.n_choice_indices = 0;
    int actor = rb_resolve_master_id(g);
    if (actor < 0 || actor > 1) actor = g->active;
    if (actor < 0 || actor > 1) actor = 0;
    /* The self_cost leg of the chosen branch needs the member the ability is
       resolving for. Rust reads gs.activating_card, which stays published for
       the whole resolution; the C restores it when the activation returns, so
       the answer path's parked host is the faithful stand-in -- published for
       the duration of the payment exactly as resolver.rs:1161 keeps it. */
    int saved_act = g->activating_card;
    if (rb_resolver_resume_host(g) >= 0) {
        g->activating_card = rb_resolver_resume_host(g);
        g->cost_tx.deferred_host = rb_resolver_resume_host(g);
    }
    /* One shot: the option is the whole answer to this prompt. */
    g->cost_tx.choice_armed = 0;
    int paid = rb_pay_cost(g, actor, cost->child[idx]);
    g->activating_card = saved_act;
    /* The parked clone was this prompt's answer side; release it unless the
       payment itself re-parked a NEW one. */
    if (g->cost_tx.parked == cost) {
        rb_effect_free(g->cost_tx.parked);
        g->cost_tx.parked = NULL;
    }
    return paid;
}
