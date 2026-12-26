/* effects/misc.c — faithful, complete C translation of
   engine/src/ability/effects/misc.rs.
   Covers: gain_resource, pay_energy, discard_until_count, restriction,
   re_yell, perform_yell, shuffle, reveal, reveal_until_chosen_card,
   play_baton_touch, place_energy_under_member, position_change, rotation,
   choice, gain_surplus_heart, custom, activation_restriction,
   choose_required_hearts, choose_target_player, pay_cost_all_discard,
   handle_both_targets, compute_valid_position_destinations,
   finalize_formation_change, position_change_with_destination. */

#include "rabuka.h"
#include "rb_flat_isa.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
/* ── forward decls ── */
void rb_effect_gain_surplus_heart(GameState *g, int actor, const AbilityEffect *e);
void rb_effect_reveal_until_target(GameState *g, int actor, AbilityEffect *e);
void rb_gain_ability(GameState *g, int actor, AbilityEffect *e);
void rb_effect_move_cards(GameState *g, int actor, AbilityEffect *e);
void rb_effect_reveal_until_chosen_card(GameState *g, int actor, AbilityEffect *e);
void rb_recalc_constants(GameState *g);
void rb_recalc_constants(GameState *g);
int  rb_pos_to_area(const char *pos);
int  rb_stage_position_index(const char *pos);
void rb_choice_set_route(RbChoice *ch, RbChoiceRoute r);
#if RB_FEAT_RULE_LOG
void rb_log_push_verdict(const char *text, const char *kind, int passed);
#endif
int  rb_ability_debug_enabled(void);

/* ability_queue.c — the "a resolution always has a current entry" guarantee
   Rust gets from the queue shape itself (a resolver only exists attached to an
   entry, and pause_for_choice pushes a dummy entry for every QueueState). The
   C can execute an effect with NO entry, so the target="both" split has to
   establish one itself; declared here because include/rabuka.h is not this
   file's to edit. See the definition for why both halves depend on it. */
int  rb_queue_ensure_current_entry(GameState *g, const char *player_id);

/* ability_queue.c — stamps the Raw route string on the current entry: the C home
   of Rust's `entry.choice_card_no = Some(ChoiceRoute::Raw(s))`
   (position.rs:151-154, :273-277, :427-431; choice.rs:3153-3158, :3178-3183).
   Both queue.rs:341 and abilities.rs:2159 read that string back to decide a
   prompt's seat, and the int choice_card_no tag cannot carry it (rabuka.h:
   Condition/Cost/Generic all tag 1).

   Declared here for the same reason rb_queue_ensure_current_entry above is:
   include/rabuka.h belongs to another file, and the local-declaration pattern
   for that is already established two lines up. */
void rb_queue_set_choice_route_raw(GameState *g, const char *raw);

/* ── shared helpers (private fns of misc.rs) ── */

static const char *eff_extra(const AbilityEffect *e, const char *k){
    if(!e) return NULL;  /* Flat ISA native primitives pass NULL (no AST). */
    for(int i=0;i<e->n_extra;i++)
        if(e->extra_k[i] && !strcmp(e->extra_k[i],k)) return e->extra_v[i];
    return NULL;
}

static int extra_true(const AbilityEffect *e, const char *k){
    const char *v = eff_extra(e,k);
    return v && (!strcmp(v,"true") || !strcmp(v,"1"));
}

static int extra_int(const AbilityEffect *e, const char *k, int dflt){
    const char *v = eff_extra(e,k);
    if(!v || !*v) return dflt;
    return atoi(v);
}

/* Split a decoded `heart_colors` array extra into parsed HeartColor values.
   The decoder serializes an ARRAY of strings as CSV and quotes any element
   that contains a comma/quote (see decode_extra_value in vm.c), so strip
   those quotes here. Returns the number of entries written to `out`. */
static int split_heart_colors(const char *csv, int *out, int max){
    if(!csv || !*csv || max<=0) return 0;
    char buf[256];
    size_t len = strlen(csv);
    if(len >= sizeof buf) len = sizeof buf - 1;
    memcpy(buf, csv, len);
    buf[len] = 0;
    int n = 0;
    char *p = buf;
    while(*p && n < max){
        while(*p==',' || *p==' ' || *p=='\t') p++;
        if(!*p) break;
        int quoted = (*p=='"');
        if(quoted) p++;
        char tok[64];
        int ti = 0;
        while(*p && ti < (int)sizeof tok - 1){
            if(quoted && *p=='"'){ p++; break; }
            if(!quoted && *p==',') break;
            if(!quoted && (*p==' ' || *p=='\t')){ p++; continue; }
            tok[ti++] = *p++;
        }
        tok[ti] = 0;
        if(ti) out[n++] = (int)rb_parse_heart_color(tok);
    }
    return n;
}

#define RB_RES_OTHER 0
#define RB_RES_BLADE 1
#define RB_RES_HEART  2

static int resource_kind(const char *s){
    if(!s) return RB_RES_OTHER;
    if(!strcmp(s,"blade") || !strcmp(s,"ブレード")) return RB_RES_BLADE;
    if(!strcmp(s,"heart") || !strcmp(s,"ハート"))  return RB_RES_HEART;
    return RB_RES_OTHER;
}

/* Threaded by rb_execute_misc_effect_ex; -1 when unknown. */
static int s_activating_card = -1;

/* Single-player view of a `target` string. `rb_misc_handle_both_targets` (below)
   rewrites "both" into "self"/"opponent" before any handler runs, so by the
   time a handler asks for its target the string is always one of the two real
   players. The "both" -> self fallback here only mirrors Rust's
   `GameState::resolve_target_player` (core/game_state/abilities.rs:2727-2746),
   which logs a WARN and returns player1 for "both" as a last resort.
   Rule 3.1.2.4.1: an effect that names no player is executed by its master --
   the `actor` default below; "opponent" is the only explicit alternative. */
static int misc_target_player(int actor, const AbilityEffect *e){
    if(e && e->target && !strcmp(e->target,"opponent")) return actor ^ 1;
    return actor;
}

/* "P1"/"P2" for the activating card's owner (stage / live / hand), else active player. */
static const char *player_prefix(const GameState *g, int card_id){
    if(card_id >= 0){
        for(int pl=0; pl<2; pl++){
            const RbPlayer *P = &g->p[pl];
            for(int q=0;q<RB_STAGE_SIZE;q++)    if(P->stage[q]==card_id)         return pl==0?"P1":"P2";
            for(int i=0;i<P->live.n;i++)         if(P->live.cards[i]==card_id)    return pl==0?"P1":"P2";
            for(int i=0;i<P->hand.n;i++)         if(P->hand.cards[i]==card_id)    return pl==0?"P1":"P2";
        }
    }
    return g->active==0 ? "P1" : "P2";
}

/* "P1 <card name>: <label>" into the rule log. */
static void rule_log_activated(const GameState *g, int card_id, const char *label){
    char name[96]; name[0]=0;
    if(card_id >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)card_id, &c)){
            if(c.name){ strncpy(name, c.name, sizeof name-1); name[sizeof name-1]=0; }
            rb_free_card(&c);
        }
    }
    char line[256];
    snprintf(line, sizeof line, "%s %s: %s",
             player_prefix(g, card_id), name, label?label:"");
    rb_log_push_verdict(line, "rule_log", 1);
}

/* gs.prohibition_effects.push("<a>:<b>"). */
static void push_prohibition(GameState *g, const char *a, const char *b){
    char out[RB_PROHIBITION_WIDTH];
    size_t cap = sizeof(out) - 1;
    size_t i = 0;
    for(const char *p=a?a:""; *p && i<cap; ) out[i++] = *p++;
    if(i < cap) out[i++]=':';
    for(const char *p=b?b:""; *p && i<cap; ) out[i++] = *p++;
    out[i]=0;
    rb_prohibition_add(g, out);
}

/* Recently-moved ring.
 *
 * Rule 9.7.4: a card moving between zones can trigger automatic abilities
 * (領域移動誘発); this bounded ring is the movement record those triggers, and
 * effects that reference recently moved cards, read. */
static void record_movement(GameState *g, int cid){
    if(cid < 0) return;
    if(g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
        g->recently_moved[g->n_recently_moved++]=cid;
    else {
        for(int i=1;i<RB_MAX_RECENTLY_MOVED;i++)
            g->recently_moved[i-1]=g->recently_moved[i];
        g->recently_moved[RB_MAX_RECENTLY_MOVED-1]=cid;
    }
}

/* Swap two stage positions (carries under_cards + stage_wait + stage_arrived).
 *
 * `stage_arrived` is the C's `Player::deployed_this_turn` (Rule 9.6.2.1.2.1 —
 * a member deployed this turn cannot be baton-touched again). Rust models that
 * set PER CARD: `deployed_this_turn: SmallVec<[i16;4]>` (core/player.rs:200),
 * consulted as `deployed_this_turn.contains(&self.stage.stage[idx])`
 * (game_setup.rs:1586, position.rs:58). The C stores it PER AREA:
 * `int stage_arrived[2][RB_STAGE_SIZE]` (rabuka.h:1747), consulted as
 * `stage_arrived[pl][area]` (zones.c:1041). The two agree only while every card
 * stays in the area it was deployed into.
 *
 * Rule 11.10 is where they part company. A position_change moves a card
 * BETWEEN areas, and the per-card set travels with it while the per-area flag
 * does not — so after any position change the C locked whatever area the card
 * LEFT and left the area it ARRIVED at unlocked, exactly inverted. That is
 * observable: a member deployed this turn into Center, position-changed to
 * Left, is still baton-touch-banned by Rust (it follows the card) while the C
 * offered the now-free Left and refused the still-occupied Center.
 *
 * Permuting the flag alongside the card is what makes the per-area storage
 * faithful for the rest of the turn. It is done here, in the ONE primitive
 * every position_change source/destination path funnels through, rather than
 * at each of the ~6 call sites, so no path can be missed.
 *
 * `record_movement` is NOT gated on this: Rust's `record_stage_position_swap`
 * (position.rs:1122-1127) fires for both swapped members regardless of
 * deployment, which is what the two calls below already did. */
static int stage_swap(GameState *g, int who, int from, int to){
    if(from<0||to<0||from>=RB_STAGE_SIZE||to>=RB_STAGE_SIZE||from==to) return 0;
    RbPlayer *P=&g->p[who];
    int a=P->stage[from], b=P->stage[to];
    int aw=P->stage_wait[from], bw=P->stage_wait[to];
    RbBag au=P->under_cards[from], bu=P->under_cards[to];
    int aa=g->stage_arrived[who][from], ab=g->stage_arrived[who][to];
    P->stage[from]=b; P->stage_wait[from]=bw; P->under_cards[from]=bu;
    P->stage[to]=a;   P->stage_wait[to]=aw;   P->under_cards[to]=au;
    /* deployed_this_turn travels with the card, not the area. */
    g->stage_arrived[who][from]=ab;
    g->stage_arrived[who][to]=aa;
    record_movement(g,a);
    if(b>=0) record_movement(g,b);
    return 1;
}

/* Duration string → RB_TEMP_* kind.
 *
 * Rule 8.4.11: at the live-win check timing, effects whose deadline is
 * 'ターンの終わりまで' or 'ライブ終了時まで' cease; `permanent` has no such
 * deadline. */
static int effect_duration(const AbilityEffect *e){
    const char *d = eff_extra(e,"duration");
    if(!d || !strcmp(d,"permanent"))      return RB_TEMP_PERM;
    if(!strcmp(d,"live_end") || !strcmp(d,"during_live")) return RB_TEMP_LIVE_END;
    return RB_TEMP_TURN_END;
}
static int duration_is_temporary(const AbilityEffect *e){
    const char *d = eff_extra(e,"duration");
    return d && strcmp(d,"permanent")!=0;
}

/* Register revert data for a temporary grant. */
static void push_temporary_effect(GameState *g, int card_id, int dur,
                                  int blade, const int heart[8]){
    if(card_id < 0 || dur == RB_TEMP_PERM) return;
    if(g->n_temp_effects >= RB_MAX_TEMP_EFFECTS) return;
    RbTempEffect te; memset(&te,0,sizeof te);
    te.card_id=card_id; te.dur=dur; te.blade=blade;
    if(heart) for(int i=0;i<8;i++) te.heart[i]=heart[i];
    g->temp_effects[g->n_temp_effects++]=te;
}

/* Grant `amount` blades to one card.
 *
 * Rust resource.rs:223-232:
 *     /// Grant `amount` blades to one card through the traced modifier API.
 *     fn grant_blade(gs: &mut GameState, effect: &AbilityEffect, card_id: i16, amount: i16) {
 *         gs.mods.add_blade_modifier_with_trace(
 *             card_id, amount, &mut gs.ability_applications,
 *             gs.activating_card.unwrap_or(-1), &effect.text,
 *         );
 *     }
 *
 * So the SOURCE of the trace is `gs.activating_card` -- NOT the target -- and the
 * LABEL is the effect's own `text`. Before this widening the C called the
 * UNTRACED rb_mods_add_blade, so `mods.trace` received score / cost / need-heart
 * applications and no blade application at all: any consumer filtering on
 * RB_EFFECT_BLADE_BONUS saw nothing. That is E13, and the blocker was exactly
 * this signature (see the CROSS-FILE REQUEST recorded at
 * src/core/modifiers.c:404-408). `gs.activating_card.unwrap_or(-1)` is already
 * `g->activating_card` in C, whose absent value is -1.
 *
 * Rule 9.9.1.5.1: a blade-count change is a numeric continuous effect, applied
 * in the 加減算 step (9.9.1.5) -- which is why it goes through the modifier API
 * rather than rewriting the card. */
static void grant_blade(GameState *g, int card_id, int amount,
                        const char *ability_text){
    if(card_id < 0) return;
    rb_mods_add_blade_with_trace(&g->mods, card_id, amount, g->activating_card,
                                 ability_text);
}

/* Grant heart-color distribution to one card; is_negative flips every entry's sign.
 *
 * Rust resource.rs:194-221:
 *     /// Grant a heart-color distribution to one card through the traced
 *     /// modifier API. Shared by every heart-granting path so sign handling
 *     /// and trace attribution cannot drift apart between copies.
 *     fn grant_heart_distribution(gs, effect_text: &str, card_id,
 *                                 distribution: &[(HeartColor, u8)],
 *                                 is_negative: bool) {
 *         for &(color, dist_count) in distribution {
 *             let dist_amount = if is_negative { -i16::from(dist_count) }
 *                               else            {  i16::from(dist_count) };
 *             gs.mods.add_heart_modifier_with_trace(
 *                 card_id, color, dist_amount, &mut gs.ability_applications,
 *                 gs.activating_card.unwrap_or(-1), effect_text);
 *         }
 *     }
 *
 * `effect_text` is Rust's own first parameter here, so the C widens the same way
 * rather than reaching for `e->text` at each site.
 *
 * Rule 9.9.1.5.1: heart counts are the other numeric continuous effect applied
 * in the same 加減算 step as blades. */
static void grant_heart_distribution(GameState *g, const char *ability_text,
                                     int card_id,
                                     const int *colors, const int *counts,
                                     int n, int is_negative){
    if(card_id < 0) return;
    for(int i=0;i<n;i++){
        int amt = is_negative ? -counts[i] : counts[i];
        rb_mods_add_heart_with_trace(&g->mods, card_id, colors[i], amt,
                                     g->activating_card, ability_text);
    }
}

/* Grant distribution and, for temporary durations, register revert data.
   Rust's apply_heart_to_card (resource.rs:234-245) likewise carries
   `effect_text: &str` as its last parameter and hands it straight to
   grant_heart_distribution, so the C threads it the same way. */
static void apply_heart_to_card(GameState *g, int card_id,
                                const int *colors, const int *counts,
                                int n, int is_negative, int dur,
                                const char *ability_text){
    grant_heart_distribution(g, ability_text, card_id, colors, counts, n,
                             is_negative);
    if (getenv("RB_YELL_DEBUG")) {
        fprintf(stderr, "[HEART_POST] cid=%d dur=%d h6=%d h3=%d n=%d colors=",
                card_id, dur, rb_mods_get_heart(&g->mods, card_id, 6),
                rb_mods_get_heart(&g->mods, card_id, 3), n);
        for (int i = 0; i < n; i++) fprintf(stderr, "%d:%d ", colors[i], counts[i]);
        fprintf(stderr, "\n");
    }
    if(dur == RB_TEMP_PERM || card_id < 0) return;
    int heart[8]; memset(heart,0,sizeof heart);
    for(int i=0;i<n;i++){
        int c=colors[i];
        if(c>=0 && c<8) heart[c] += is_negative ? -counts[i] : counts[i];
    }
    push_temporary_effect(g, card_id, dur, 0, heart);
}

static int card_appeared_this_turn(const GameState *g, int cid){
    for(int i=0;i<g->n_cards_appeared_this_turn;i++)
        if(g->cards_appeared_this_turn[i]==cid) return 1;
    return 0;
}

/* ── group_names: one entry, never the whole joined CSV ─────────────────────
 *
 * Rust models `group_names` as a Vec<String>; the C bytecode decoder flattens
 * it into ONE comma-joined extra. `AbilityEffect::group_name()` (core/card.rs
 * :2462) is `group_names.first()` — ONE name. This is the shape used where a
 * single name is stamped onto a Choice: target.rs:364
 * `.group(effect.group_name().map(|s| s.to_string()))`.
 *
 * util.c carries rb_group_name_first / rb_effect_group_name /
 * rb_card_matches_effect_group for exactly this, but all three are `static` and
 * are NOT declared in include/rabuka.h, so this file keeps a local twin rather
 * than editing a file this change does not own. */
static const char *misc_group_name_first(const char *group_csv, char *buf, size_t bufsz)
{
    if(!group_csv || !*group_csv) return NULL;
    const char *comma = strchr(group_csv, ',');
    size_t len = comma ? (size_t)(comma - group_csv) : strlen(group_csv);
    if(!buf || bufsz == 0) return group_csv;
    if(len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_csv, len);
    buf[len] = '\0';
    return buf;
}

/* ── group_names: the WHOLE list, `.any()` — not `.first()` ───────────────────
 *
 * `misc_group_name_first` above is `.first()` (core/card.rs:2462) and is what
 * the Choice-stamping sites want. `check_group` (util.rs:1518-1529) and
 * `compute_valid_position_destinations` (position.rs:750-754) instead run
 * `group_names.iter().any(|g| card_matches_group_str(db, id, Some(g)))` over
 * the WHOLE list. The wire flattens that list into one comma-joined extra, so
 * the `.any()` has to split it back out; comparing the joined string as a
 * single token matches nothing for any multi-entry list.
 *
 * Mirrors util.c's local_group_csv_any over a NUL-terminated CSV. Empty and
 * whitespace-only entries are skipped rather than treated as a name that matches
 * nothing, which is what `filter(|g| !g.is_empty())` does on the Rust side
 * before the `.any()` (util.rs:1519-1524). */
static int misc_group_name_any(int card_id, const char *group_csv)
{
    if(!group_csv || !*group_csv) return 0;
    const char *p = group_csv;
    while(*p){
        while(*p==',' || *p==' ') p++;
        if(!*p) break;
        const char *start = p;
        while(*p && *p!=',' && *p!=' ') p++;
        size_t len = (size_t)(p - start);
        if(len && len < 128){
            char buf[128];
            memcpy(buf, start, len);
            buf[len] = '\0';
            if(rb_card_matches_group_str(card_id, buf)) return 1;
        }
    }
    return 0;
}

static int is_selected_card(const GameState *g, int cid){
    for(int i=0;i<g->n_selected_cards;i++)
        if(g->selected_cards[i]==cid) return 1;
    return 0;
}

/* query.rs:73-91: with `distinct` set, excluding a card also excludes every
   candidate that shares its NAME (「名前の異なる」), not just its id. Keyed on
   the same normalized name the Rust exclude_names set uses. */
static int misc_name_is_selected(const GameState *g, int cid){
    char nm[128];
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    rb_card_normalize_name(c.name ? c.name : "", nm, sizeof nm);
    rb_free_card(&c);
    for (int i = 0; i < g->n_selected_cards; i++) {
        char other[128];
        Card o;
        if (!rb_decode_card_by_index((uint32_t)g->selected_cards[i], &o)) continue;
        rb_card_normalize_name(o.name ? o.name : "", other, sizeof other);
        rb_free_card(&o);
        if (!strcmp(nm, other)) return 1;
    }
    return 0;
}

#define RB_MISC_MAX_TARGETS (RB_STAGE_SIZE + RB_MAX_RECENTLY_MOVED)

/* util::matching_ids_filtered over the target's stage. */
static int collect_stage_candidates(const GameState *g, int who,
                                    const AbilityEffect *e,
                                    int exclude_self_id, int exclude_selected,
                                    int *out, int max){
    const RbPlayer *P=&g->p[who];
    const char *ctype  = e->card_type_field[0] ? e->card_type_field : NULL;
    const char *group  = eff_extra(e,"group_names");
    const char *chars  = eff_extra(e,"characters");
    const char *pos    = eff_extra(e,"position");
    const char *timing = eff_extra(e,"timing_condition");
    int pos_idx = pos ? rb_stage_position_index(pos) : -1;
    /* same_name (target.rs:54-74 same_name_targets): keep only stage members
       whose NAME matches a card moved as cost. No moved card -> empty. */
    int same_name = extra_true(e, "same_name");
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(const char *, ref_names, RB_MAX_RECENTLY_MOVED);
    if (!ref_names) return 0;
#else
    const char *ref_names[RB_MAX_RECENTLY_MOVED];
#endif
    int n_ref = 0;
    if (same_name) {
        const int *moved_src = g->recently_moved;
        int n_moved_src = g->n_recently_moved;
        if (n_moved_src <= 0 && g->mods.n_last_cost_moved_card_ids > 0) {
            moved_src = g->mods.last_cost_moved_card_ids;
            n_moved_src = g->mods.n_last_cost_moved_card_ids;
        }
        for (int i = 0; i < n_moved_src && n_ref < RB_MAX_RECENTLY_MOVED; i++) {
            Card rc;
            if (rb_decode_card_by_index((uint32_t)moved_src[i], &rc)) {
                const char *nm = rc.name_idx ? rb_card_string(rc.name_idx) : NULL;
                if (nm && *nm) ref_names[n_ref++] = nm;
                rb_free_card(&rc);
            }
        }
    }
    if (same_name)
        fprintf(stderr, "[SAME_NAME] n_ref=%d rec_moved=%d last_cost_moved=%d\n",
                n_ref, g->n_recently_moved, g->mods.n_last_cost_moved_card_ids);
    /* same_name steps run back-to-back (blade then heart over the same
       candidates); the blade step's picked target lands in selected_cards,
       and excluding it here would empty the heart step's candidate set
       (Rust filters heart candidates by same_name independently,
       resource.rs:2033). */
    if (same_name) exclude_selected = 0;
    int n=0;
    /* modifiers.rs:1814-1833 requires_under_card: keep only members that have
       a MEMBER card underneath. There is no C field for it -- the decoder keeps
       the wire key as a generic extra -- so it is read here, on the same slot
       loop. */
    const char *req_under = eff_extra(e, "requires_under_card");
    int need_under = req_under && (!strcmp(req_under, "true") || !strcmp(req_under, "1"));
    const char *cp_prop = eff_extra(e, "card_property");
    const char *neg_prop = eff_extra(e, "negation");
    int negate_prop = neg_prop && !strcmp(neg_prop, "true");
    for(int q=0;q<RB_STAGE_SIZE && n<max;q++){
        int cid=P->stage[q];
        if(cid==RB_EMPTY_SLOT) continue;
        if(exclude_self_id>=0 && cid==exclude_self_id) continue;
        if(need_under){
            int has=0;
            for(int k=0;k<P->under_cards[q].n;k++)
                if(rb_card_is_member(P->under_cards[q].cards[k])){ has=1; break; }
            if(!has) continue;
        }
        if(pos_idx>=0 && pos_idx!=q) continue;
        if(ctype && !rb_card_matches_type(cid,ctype)) continue;
        if(same_name){
            Card cc; int hit = 0;
            if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                const char *nm = cc.name_idx ? rb_card_string(cc.name_idx) : NULL;
                if (nm) for (int r = 0; r < n_ref; r++)
                    if (!strcmp(nm, ref_names[r])) { hit = 1; break; }
                rb_free_card(&cc);
            }
            if (!hit) continue;
        }
        /* target.rs:243 `let mut prelim_filter = effect.filter_subset();` ->
           util.rs:2022 matching_ids_filtered -> CardFilter::matches ->
           check_group (util.rs:1484-1499), which accepts `group` (the first
           entry) OR any of `groups` (the whole list). So Rust here really IS
           any-of-list and a split-and-accept-any compare is the right shape --
           but it is NOT APPLIED here, and the reason is measured, not stylistic.

           util.c's rb_card_matches_group_str is a LOOSE port of util.rs's
           card_matches_group_str for 虹ヶ咲: the whole-CSV compare below
           matched nothing at all, so this filter read as "reject every card",
           and two suites whose Rust expectations are REJECTIONS
           (parity_gain_delta's kasumi_..._only_to_other_nijigasaki, and
           parity_blades2's q271_ab0_non_niji_member_no_blade, a direct port of
           the Rust test of the same name asserting get_blade_modifier(m) == 0)
           were green by that accident. Switching this site to any-of-list turned
           5 such cases RED in the file-isolated A/B. The same applies to
           rb_misc_position_destinations below (position.rs:746-754).

           score.c already carries the strict port and documents the same
           problem at score.c:175-180. Until util.c's matcher is corrected
           (util.c is not this change's to edit), keeping the whole-CSV compare
           preserves the rejection these suites pin. */
        if(group && !rb_card_matches_group_str(cid,group)) continue;
        /* target.rs:243 prelim_filter = effect.filter_subset() -> CardFilter::
           matches applies cost_limit / cost_limit_operator. Without it a
           「コスト10以上の『蓮ノ空』のメンバー」 prompt offered every group
           member (parity_blades_live_start cl1_010: a cost-5 member selected). */
        {
            int cl_limit = -1;
            const char *cl_op = NULL;
            for (int i = 0; i < e->n_extra; i++) {
                if (!e->extra_k[i]) continue;
                if (!strcmp(e->extra_k[i], "cost_limit")) cl_limit = atoi(e->extra_v[i]);
                if (!strcmp(e->extra_k[i], "cost_limit_operator")) cl_op = e->extra_v[i];
            }
            if (cl_limit >= 0 && !rb_card_matches_cost_limit(cid, cl_limit, cl_op)) continue;
        }
        /* CardFilter::matches also applies the NEGATED filters (util/filter.rs):
           exclude_group_names / exclude_characters drop a candidate that
           matches the named set. Without this the you 4a gain
           (「『Aqours』以外のメンバー1人に…」) treated the Aqours members as
           eligible targets. */
        {
            const char *excl_group = eff_extra(e,"exclude_group_names");
            if(excl_group && *excl_group && rb_card_matches_group_str(cid,excl_group)) continue;
            const char *excl_chars = eff_extra(e,"exclude_characters");
            if(excl_chars && *excl_chars){
                const char *names[1]={excl_chars};
                if(rb_card_matches_characters(cid,names,1)) continue;
            }
        }
        if(cp_prop && *cp_prop){
            Card c;
            const Card *card = rb_decode_card_by_index((uint32_t)cid,&c) ? &c : NULL;
            int passes = rb_check_card_property(cp_prop, negate_prop, card);
            if(card) rb_free_card(&c);
            if(!passes) continue;
        }
        /* target.rs:354-363 -> util::filter_current_blade (filter.rs:810-832):
           the CURRENT blade (printed + modifiers) must satisfy blade_limit.
           This collector never applied it, so a 「ブレード3以下のメンバー」 gain
           landed on a 3-blade and a 2-blade member alike (parity_hearts_live_
           start Fire Bird). */
        {
            int bl_limit = -1;
            const char *bl_op = NULL;
            for (int i = 0; i < e->n_extra; i++) {
                if (!e->extra_k[i]) continue;
                if (!strcmp(e->extra_k[i], "blade_limit")) bl_limit = atoi(e->extra_v[i]);
                if (!strcmp(e->extra_k[i], "blade_limit_operator")) bl_op = e->extra_v[i];
            }
            if (bl_limit >= 0) {
                Card bc; int blade = 0;
                if (rb_decode_card_by_index((uint32_t)cid, &bc)) { blade = bc.blade; rb_free_card(&bc); }
                blade += rb_mods_get_blade((RbMods *)&g->mods, cid);
                if (!rb_compare_counts(bl_op, blade, bl_limit)) continue;
            }
        }
        if(chars){
            const char *names[1]={chars};
            if(!rb_card_matches_characters(cid,names,1)) continue;
        }
        if(timing){
            if(!strcmp(timing,"appeared_this_turn")){
                if(!card_appeared_this_turn(g,cid)) continue;
            } else if(!strcmp(timing,"moved_this_turn")){
                if(cid>=RB_MAX_CARD_IDS || !rb_moved_this_turn_get(g,cid)) continue;
            }
        }
        if(exclude_selected){
            if(is_selected_card(g,cid)) continue;
            /* vm.c:1187-1195: distinct="card_name" sets distinct_flag; the
               saved step must drop same-NAMED cards too (M3/M4). */
            if(e->distinct_flag && misc_name_is_selected(g,cid)) continue;
        }
        out[n++]=cid;
    }
    return n;
}

/* Per-unit multiplier: matching_count / per_unit_count * per_unit_base. */
static int calculate_gain_multiplier(const GameState *g, int who,
                                     const AbilityEffect *e,
                                     int per_unit, int base_count,
                                     const char *per_unit_type){
    if(!per_unit) return base_count;
    const char *loc  = eff_extra(e,"location");
    const char *zone = loc ? loc : per_unit_type;
    /* per_unit.rs:621-637 PerUnitOverride::PreviousMovedCards -- the cards the
       preceding action moved are the unit pool, NOT a zone tally. With a
       recipient POSITION named, `card_type` describes the recipient and is
       cleared for the count (the group stays). Without this override
       PL!S-cl1-013-CL counted its host's under-cards, PL!S-cl1-010-CL counted
       the host's under-cards, and both granted nothing. */
    if(eff_extra(e,"per_unit_source") &&
       !strcmp(eff_extra(e,"per_unit_source"),"previous_moved_cards")){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, pf_heap);
        if (!pf_heap) return base_count;
#define pf (*pf_heap)
#else
        RbCardFilter pf;
#endif
        rb_effect_filter_subset(e, &pf);
        if(eff_extra(e,"position")) pf.card_type[0] = 0;
        int n = rb_count_matching_filter(&pf, g->resolution_moved, g->n_resolution_moved);
        int puc = e->per_unit_count > 0 ? e->per_unit_count : extra_int(e,"per_unit_count",1);
        if(puc <= 0) puc = 1;
        int units = n / puc;
        int cap = e->repeat_limit > 0 ? e->repeat_limit : extra_int(e,"repeat_limit",0);
        if(cap > 0 && units > cap) units = cap;
        int base = extra_int(e,"resource_icon_count", e->count>0 ? e->count : 1);
        if(base < 0) base = 1;
        if(getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[GAIN_PREVMOVED] moved=%d matched=%d units=%d base=%d\n",
                    g->n_resolution_moved, n, units, base);
        return units * base;
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    }
    /* per_unit.rs:845-858 `per_unit_zone`: "card" and "hand" are the HAND zone
       (a 「手札2枚につき」 per-unit clause decodes per_unit_type="card"). The C
       passed "card" straight to rb_count_in_zone, which knows no such bag, so
       the multiplier was always 0 (parity_blades_live_start hand-pair cases). */
    if(zone && (!strcmp(zone,"card") || !strcmp(zone,"hand"))) zone = "hand";
    int matching=0;
    int helper_units = -1;   /* >= 0: matching already went through the divisor */
    /* per_unit.rs:518-524 PaidEnergy + resource.rs:1251/402: 「支払ったEに
       つき」 counts EVERY energy tapped in the current cost step, accumulated
       across one-by-one capped/any-number re-prompts in
       mods.last_cost_energy_count. Falling into the generic zone tally gave a
       constant 1 no matter how many energy were paid (PL!SP-bp4-022-N). */
    if(zone && !strcmp(zone,"paid_energy")) matching = g->mods.last_cost_energy_count;
    else if(zone && !strcmp(zone,"つ")) matching = g->p[who].energy_active;
    else if(zone && strcmp(zone,"under_member") && strcmp(zone,"discard") &&
            strcmp(zone,"waitroom") && strcmp(zone,"waitroom_card") &&
            strcmp(zone,"energy_deck")){
        /* The generic zone tally is rust resolve_per_unit_count with the FULL
           CardFilter (util.rs:2592-2656 + count_filtered :2753-2773), already
           ported as rb_constant_per_unit_units (hearts.rs:52-114). The old raw
           rb_count_in_zone ignored every filter term, so a per-unit clause with
           cost_limit / card_type / group counted unrelated cards
           (parity_blades_live_start cl1_010 cost threshold, triple discard).
           The helper applies per_unit_count and the `max` cap itself, hence
           helper_units below skips the divisor. */
        helper_units = rb_constant_per_unit_units(e, g, who, s_activating_card);
    }
    else if(zone) matching = rb_count_in_zone(g, who, zone);
    /* under_member is not a plain zone count. per_unit.rs:906-963:
       under_member_cards(player, host) scopes to the HOST's under-cards, then
       count_filtered applies the effect's CardFilter (card_type / group /
       card_property) and apply_distinct_filter dedupes by name. The old
       rb_count_in_zone path counted every under-card raw, so 桜坂しずく's
       「名前の異なるメンバーカード1枚につき」 counted duplicates (got 3
       expected 2) and ignored the member_card filter. */
    if(zone && !strcmp(zone,"under_member")){
        /* per_unit.rs:912-925 scopes to the HOST's under-cards when the caller
           knows which member's ability this is. s_activating_card is that host
           on the misc execution path (misc.c:2835); g->activating_card is the
           queue-path fallback. Reading only the latter left both Sayaka /
           Shizuku instances counting all six under-cards (got 6 expected 3). */
        int host = s_activating_card;
        if(host < 0) host = g->activating_card;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, pool, RB_MAX_ZONE);
        RB_TIGHT_HEAP_ARRAY(int, kept, RB_MAX_ZONE);
        if (!pool || !kept) return base_count;
#else
        int pool[RB_MAX_ZONE];
        int kept[RB_MAX_ZONE];
#endif
        int np = 0;
        if(host >= 0){
            for(int sl=0; sl<RB_STAGE_SIZE; sl++)
                if(g->p[who].stage[sl]==host){
                    for(int k=0;k<g->p[who].under_cards[sl].n && np<RB_MAX_ZONE;k++)
                        pool[np++]=g->p[who].under_cards[sl].cards[k];
                    break;
                }
        } else {
            for(int sl=0; sl<RB_STAGE_SIZE; sl++)
                for(int k=0;k<g->p[who].under_cards[sl].n && np<RB_MAX_ZONE;k++)
                    pool[np++]=g->p[who].under_cards[sl].cards[k];
        }
        const char *uct = e->card_type_field[0] ? e->card_type_field : NULL;
        const char *ugr = eff_extra(e,"group_names");
        const char *ucp = eff_extra(e,"card_property");
        const char *uneg = eff_extra(e,"negation");
        int nk = 0;
        for(int i=0;i<np;i++){
            int cid = pool[i];
            if(uct && *uct && !card_matches_card_type_filter(cid, uct)) continue;
            if(ugr && !misc_group_name_any(cid, ugr)) continue;
            if(ucp && *ucp){
                Card c;
                const Card *card = rb_decode_card_by_index((uint32_t)cid,&c) ? &c : NULL;
                int passes = rb_check_card_property(ucp, uneg && !strcmp(uneg,"true"), card);
                if(card) rb_free_card(&c);
                if(!passes) continue;
            }
            kept[nk++] = cid;
        }
        const char *ds = eff_extra(e,"distinct");
        RbDistinctType dt = RB_DISTINCT_NONE;
        if(ds){
            if(!strcmp(ds,"card_name")) dt = RB_DISTINCT_CARDNAME;
            else if(!strcmp(ds,"true")) dt = RB_DISTINCT_TRUE;
            else if(!strcmp(ds,"distinct")) dt = RB_DISTINCT_DISTINCT;
        }
        fprintf(stderr, "[UNDER_MEMBER_COUNT] host=%d pool=%d kept=%d distinct=%s\n",
                host, np, nk, ds ? ds : "-");
        if(dt == RB_DISTINCT_CARDNAME){
            /* query.rs:184-185: for DistinctType::CardName the per-unit count
               is the JOINT-AWARE unit count (Q278/Q279), not a plain name
               dedupe -- a joint card adds a unit only when it introduces a
               name no single card already has. */
            matching = rb_count_distinct_member_name_units(kept, nk);
        } else if(rb_distinct_should_dedupe(dt)){
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, deduped, RB_MAX_ZONE);
            if (!deduped) return base_count;
#else
            int deduped[RB_MAX_ZONE];
#endif
            nk = rb_apply_distinct_filter(kept, nk, dt, deduped, RB_MAX_ZONE);
            matching = nk;
        } else {
            matching = nk;
        }
    }
    if(per_unit_type &&
       (!strcmp(per_unit_type,"discard") || !strcmp(per_unit_type,"waitroom") ||
        !strcmp(per_unit_type,"waitroom_card"))){
        if(g->n_recently_moved > 0){
            /* Rust resolve_per_unit_matching_count applies the effect's WHOLE
               CardFilter (group_names + card_type + card_property + negation)
               to the moved set (per_unit.rs:960-962 count_filtered); the C
               copied only group/type, so a `card_property: has_blade_heart`
               negation counted every replaced member (full_round A1/A2).
               rb_effect_filter_subset is CardFilter::from_effect and
               rb_count_matching_filter is its matcher. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbCardFilter, pf2_heap);
            if (!pf2_heap) return base_count;
#define pf (*pf2_heap)
#else
            RbCardFilter pf;
#endif
            rb_effect_filter_subset(e, &pf);
            matching = rb_count_matching_filter(&pf, g->recently_moved, g->n_recently_moved);
        } else {
            matching = g->mods.last_cost_discard_count;
        }
#ifdef RB_PROFILE_TIGHT
#undef pf
#endif
    } else if(per_unit_type && !strcmp(per_unit_type,"energy_deck")){
        matching = g->n_recently_moved;
    }
    int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count : extra_int(e,"per_unit_count",1);
    if(per_unit_count <= 0) per_unit_count = 1;
    int units = (helper_units >= 0) ? helper_units : matching / per_unit_count;
    int is_max = extra_true(e,"max");
    if(is_max && e->count>0 && units > e->count) units = e->count;
    int cap = e->repeat_limit > 0 ? e->repeat_limit : extra_int(e,"repeat_limit",0);
    if(cap>0 && units>cap) units = cap;
    int per_unit_base = is_max ? 1
        : extra_int(e,"resource_icon_count", e->count>0 ? e->count : 1);
    if(per_unit_base < 0) per_unit_base = 1;
    return units * per_unit_base;
}

/* Rust's entry.conditional_choice (Option<ConditionalChoice>) home (rules.c).
   Declared before resolve_gain_resource_targets, which reads it. */
extern const char *rb_rules_get_conditional_choice(GameState *g);
extern void rb_rules_set_conditional_choice(GameState *g, const char *value);

/* Target sets for gain_resource. */
typedef struct {
    int  blade[RB_MISC_MAX_TARGETS];
    int  n_blade;
    int  heart[RB_MISC_MAX_TARGETS];
    int  n_heart;
    int  heart_color;   /* -1 = unspecified → RB_HEART_ALL at apply time */
    int  final_count;
} GainTargets;

/* Local Condition field readers (condition.c's find_val/get_bool/get_cond are
   static to that TU; rabuka.h exports only rb_cond_get_str). */
static int misc_cond_bool(const Condition *c, const char *key, int def) {
    if (!c) return def;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        if (!c->fields[i].key || strcmp(c->fields[i].key, key)) continue;
        const CondValue *v = &c->fields[i].v;
        if (v->tag == RB_TAG_TRUE)  return 1;
        if (v->tag == RB_TAG_FALSE) return 0;
        if (v->tag == RB_TAG_STR && v->s) return !strcmp(v->s, "true");
        return def;
    }
    return def;
}
static const Condition *misc_cond_obj(const Condition *c, const char *key) {
    if (!c) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, key) &&
            c->fields[i].v.tag == RB_TAG_OBJVAR)
            return c->fields[i].v.cond;
    return NULL;
}

/* Resolve which stage members receive the resource. */
static void resolve_gain_resource_targets(GameState *g, int who,
        const AbilityEffect *e, int kind, int count,
        int per_unit, const char *per_unit_type,
        int is_all, int is_self_target, int exclude_self_id,
        int activating, GainTargets *out){
    memset(out,0,sizeof *out);
    out->heart_color = -1;
    out->final_count = calculate_gain_multiplier(g,who,e,per_unit,count,per_unit_type);
    /* resource.rs:1660-1699 resolve_special_targets: a BATON-TOUCH condition
       resolves its recipient set from the baton event, not from a stage
       filter. `baton_touch_trigger` -> every member that arrived by baton
       this turn; a movement:baton_touch condition on the REPLACED member
       (location discard/waitroom) -> the arriving member only
       (「そのバトンタッチで登場したメンバー」). The C had no such arm, so a
       member_card filter collected the whole stage and the printed count
       spread the blades over bystanders too (PL!-PR-025-PR: +2 on a
       bystander). Blade only: the heart color resolution below must still
       run for a heart grant. */
    if (kind == RB_RES_BLADE && e && e->condition) {
        const char *mv = rb_cond_get_str(e->condition, "movement");
        if (mv && !strcmp(mv, "baton_touch")) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, only, RB_MISC_MAX_TARGETS);
            if (!only) return;
#else
            int only[RB_MISC_MAX_TARGETS];
#endif
            int n_only = 0;
            if (misc_cond_bool(e->condition, "baton_touch_trigger", 0)) {
                for (int i = 0; i < g->n_baton_touch_arriving_card_ids &&
                                n_only < RB_MISC_MAX_TARGETS; i++)
                    only[n_only++] = g->baton_touch_arriving_card_ids[i];
            } else {
                const char *loc = rb_cond_get_str(e->condition, "location");
                if (!loc) {
                    const Condition *te = misc_cond_obj(e->condition, "trigger_event");
                    loc = rb_cond_get_str(te, "location");
                }
                int self_replaced = loc && (!strcmp(loc, "discard") ||
                                            !strcmp(loc, "waitroom"));
                if (self_replaced && g->baton_touch_arriving_card_id >= 0)
                    only[n_only++] = g->baton_touch_arriving_card_id;
            }
            if (n_only > 0) {
                for (int i = 0; i < n_only; i++) out->blade[out->n_blade++] = only[i];
                return;
            }
        }
    }
    if (per_unit || extra_true(e, "same_name"))
        fprintf(stderr, "[GAIN_TGT] kind=%d final=%d per_unit=%d same_name=%d\n", kind, out->final_count, per_unit, extra_true(e,"same_name"));

    int tc       = extra_int(e,"target_count",-1);
    int distinct = (e && e->distinct_flag) || extra_true(e,"distinct");
    int has_sel  = (tc>=0) || distinct;
    int from_sel = extra_true(e,"target_from_selection");
    int multi    = extra_true(e,"multiple_targets");
    int nsel     = g->n_selected_cards;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[GAIN_SEL] kind=%d tc=%d distinct=%d from_sel=%d multi=%d nsel=%d act=%d host=%d\n",
                kind, tc, distinct, from_sel, multi, nsel, activating, g->activating_card);

    /* resource.rs:1731-1758 selection_targets_still_valid -- a raw selection is
       a valid RECIPIENT set only while each selected card still sits in a
       grantable zone (stage / live / success) or was never moved. The replay
       selected a card out of the revealed pool and put it into HAND, which is
       not grantable, so a bare blade step must NOT hand the blade to it -- Rust
       falls through to the self fallback and grants the activating member
       (parity_cost_and_effect O2: maki's ブレード×3 went to the recovered card). */
    int sel_valid = (nsel > 0);
    for (int i = 0; i < nsel && sel_valid; i++) {
        int cid = g->selected_cards[i];
        int still = 0;
        for (int q = 0; q < RB_STAGE_SIZE; q++)
            if (g->p[who].stage[q] == cid) { still = 1; break; }
        if (!still) for (int q = 0; q < g->p[who].live.n; q++)
            if (g->p[who].live.cards[q] == cid) { still = 1; break; }
        if (!still) for (int q = 0; q < g->p[who].success.n; q++)
            if (g->p[who].success.cards[q] == cid) { still = 1; break; }
        if (still) continue;
        int moved = 0;
        for (int q = 0; q < g->n_recently_moved; q++)
            if (g->recently_moved[q] == cid) { moved = 1; break; }
        if (moved) sel_valid = 0;
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cand, RB_MISC_MAX_TARGETS);
    if (!cand) return;
#else
    int cand[RB_MISC_MAX_TARGETS];
#endif
    /* resource.rs:2304-2319 -- all_candidates is collected ONLY when the effect
       carries a blade filter (card_type / group / characters) or is_all;
       otherwise it is EMPTY (Rust's `else { SmallVec::new() }`), which is what
       lets the SELF fallback below be reachable at all. */
    const char *ctype = (e && e->card_type_field[0]) ? e->card_type_field : NULL;
    const char *group = eff_extra(e,"group_names");
    const char *chars = eff_extra(e,"characters");
    int has_blade_filter = (ctype && *ctype) || (group && *group) || (chars && *chars) ||
                           extra_true(e,"filter_targets_by_heart_colors");
    int nc = 0;
    if (has_blade_filter || is_all)
        nc = collect_stage_candidates(g,who,e,exclude_self_id,
                                      (has_sel && nsel>0) && !extra_true(e,"same_name"),
                                      cand, RB_MISC_MAX_TARGETS);

    /* blade targets */
    if(from_sel){
        for(int i=0;i<nsel && out->n_blade<RB_MISC_MAX_TARGETS;i++)
            out->blade[out->n_blade++]=g->selected_cards[i];
    } else if(tc>=0){
        if(nsel>0 && nc==0)
            for(int i=0;i<nsel && out->n_blade<tc;i++)
                out->blade[out->n_blade++]=g->selected_cards[i];
        else
            for(int i=0;i<nc && out->n_blade<tc;i++)
                out->blade[out->n_blade++]=cand[i];
    } else if(nsel>0 && !distinct && sel_valid){
        for(int i=0;i<nsel && out->n_blade<RB_MISC_MAX_TARGETS;i++)
            out->blade[out->n_blade++]=g->selected_cards[i];
    } else if(nc==0 && tc<0 && !is_all && exclude_self_id<0){
        /* resource.rs:1602-1621 -- blade_targets EMPTY, no target_count and not
           exclude_self: the SELF fallback, i.e. this member only. Deliberately
           NOT gated on the filter being absent: Rust reaches this arm whenever
           the candidate list came out empty, including a filter that matched
           nothing. The self id follows the same two-carrier convention as the
           under_member block below: s_activating_card on the misc execution
           path, g->activating_card on the queue path. */
        int self_id = activating >= 0 ? activating : g->activating_card;
        /* During queue resolution activating_card IS the current entry's card
           (rb_process_current_ability publishes it), so the entry is the last
           faithful carrier when both fields are unset -- measured on
           parity_rules_conditions A3_rainbow, where the live-window grant saw
           activating=-1 and activating_card unset. */
        if(self_id < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            self_id = g->queue.entries[g->queue.cur].card_id;
        if(self_id>=0) out->blade[out->n_blade++]=self_id;
    } else {
        /* resource.rs:1627-1636 -- the final else: `let targets = if is_all {
           blade_targets.iter().copied().collect() } else {
           blade_targets.iter().take(final_count as usize)... }`. The C had NO
           clamp, so a per-unit grant with several filter-matched candidates
           applied its full value to EVERY candidate (parity_blade_under EXTRA:
           activating=3006 spread +1 to both しずく instances, lim=2 with
           final=1). */
        int lim = is_all ? RB_MISC_MAX_TARGETS : out->final_count;
        if (lim < 0) lim = 0;
        if (lim > RB_MISC_MAX_TARGETS) lim = RB_MISC_MAX_TARGETS;
        for(int i=0;i<nc && out->n_blade<lim;i++)
            out->blade[out->n_blade++]=cand[i];
    }

    /* heart color — Rust resolve_gain_resource_targets (misc.rs:1811-1814):
         heart_color_inner = single_fixed_heart
             .or(effect.heart_color_any())
             .or(effect.heart_colors_any().first())
       where `single_fixed_heart` is the answer to a preceding heart-color
       choice. The C port parks that answer in `queue.selected_heart_color`,
       whose "unset" sentinel is -1 — but a caller that memsets the state
       without running rb_queue_init() leaves it at 0, and 0 is a legal color
       (Heart00 / colorless), so `>= 0` alone cannot mean "a choice answered".
       Testing it first therefore turned EVERY fixed-colour heart grant into a
       wildcard grant. Resolve what the effect itself declares, and fall back to
       the queued answer only for effects that declare no colour of their own —
       which is exactly the shape a heart-colour choice feeds. When nothing is
       declared at all, `queue.selected_heart_color` keeps Rust's unspecified
       default (misc.rs:927 parses HEART_ALL_KEY = "heart00" = index 0). */
    {
        const char *hc = eff_extra(e,"heart_color");
        /* Rust resolve_single_fixed_heart (resource.rs:787-845) checks the
           answered colour FIRST (entry.conditional_choice), then heart_color,
           then heart_colors.first(). The C kept the answer in
           queue.selected_heart_color but never preferred it, so a 3-colour
           choice was always overridden by the list's first entry. The answer
           is recorded through RbRulesState's conditional_choice latch
           (rb_rules_set_conditional_choice), the C home for that field. */
        const char *answered = rb_rules_get_conditional_choice(g);
        if(answered && *answered){
            out->heart_color = (int)rb_parse_heart_color(answered);
        } else if(hc){
            out->heart_color = (int)rb_parse_heart_color(hc);
        } else {
            int first[8];
            if(split_heart_colors(eff_extra(e,"heart_colors"), first, 8) > 0)
                out->heart_color = first[0];
            else if(g->queue.selected_heart_color >= 0)
                out->heart_color = g->queue.selected_heart_color;
        }
    }

    if (extra_true(e, "same_name"))
        fprintf(stderr, "[GAIN_TGT2] kind=%d nc=%d n_blade=%d nsel=%d has_sel=%d blade0=%d\n",
                kind, nc, out->n_blade, nsel, has_sel, out->n_blade > 0 ? out->blade[0] : -1);
    /* heart targets -- ctype/group/chars are declared above the blade block
       (they decide all_candidates there too, resource.rs:2304-2319). */
    if(kind==RB_RES_HEART && per_unit && per_unit_type &&
       !strcmp(per_unit_type,"energy_deck") &&
       g->mods.n_last_under_move_host_ids > 0){
        for(int i=0;i<g->mods.n_last_under_move_host_ids && out->n_heart<RB_MISC_MAX_TARGETS;i++)
            out->heart[out->n_heart++]=g->mods.last_under_move_host_ids[i];
    } else if(kind==RB_RES_HEART && per_unit && per_unit_type &&
              !strcmp(per_unit_type,"under_member") &&
              !(eff_extra(e,"per_unit_source") &&
                !strcmp(eff_extra(e,"per_unit_source"),"previous_moved_cards")) &&
              activating>=0){
        /* MEASURED against the Rust oracle (effects_tests
           two_live_start_sayaka_instances_count_only_their_own_under_cards,
           RUST_LOG=debug): the heart gain's only apply log is absent, so Rust
           takes apply_heart_resource's SELF branch and grants to the
           activating card alone -- each sayaka ends with heart05=3, not 6.
           The C resolved the recipient from the candidate stage set
           (card_type=member_card matches BOTH sayakas), so every instance
           accumulated the other's grant. The counted set here is the host's
           own under-cards (per_unit.rs under_member), so the host is the
           recipient. */
        out->heart[out->n_heart++]=activating;
    } else if(from_sel){
        for(int i=0;i<nsel && out->n_heart<RB_MISC_MAX_TARGETS;i++)
            out->heart[out->n_heart++]=g->selected_cards[i];
    } else if(nsel>0 && !distinct && sel_valid && !per_unit){
        /* The preceding step's pick IS the heart target -- Rust's heart branch
           (resource.rs:2011-2024) takes `selected_for_current` whenever the
           selection is non-empty and still a valid recipient set
           (selection_targets_still_valid, resource.rs:1731-1756), not only for
           the same_name shape. The C used to require membership of `cand` --
           the BLADE-filter match set -- which is EMPTY for a heart action with
           no card_type/group/characters filter, so a member selected by the
           preceding step never received its heart (parity_cce_gaps g1/g2/g5),
           and a plain target_count heart re-derived candidates while
           EXCLUDING the picked member (parity_jidou 村野さやか ab#0).
           `per_unit` stands in for Rust's selection_is_count_source.
           `multi` adds the activating member only in Rust's use_raw arm
           (resource.rs:1997-2008), i.e. when no selection filter is set. */
        for(int i=0;i<nsel && out->n_heart<RB_MISC_MAX_TARGETS;i++)
            out->heart[out->n_heart++]=g->selected_cards[i];
        if(multi && !has_sel && activating>=0 && !is_selected_card(g,activating) &&
           out->n_heart < RB_MISC_MAX_TARGETS)
            out->heart[out->n_heart++]=activating;
    } else if(kind==RB_RES_HEART){
        if(!ctype && !group && !chars && tc<0 && !distinct && !is_all){
            /* The same SELF fallback chain as the blade leg above
               (resource.rs:1602-1621 applies to heart_targets too): the
               activating card, else the published g->activating_card, else
               the current entry's card. Requiring `activating >= 0` alone
               dropped the heart half of a paired blade+heart grant whose
               activation ran through the queue (parity_wave1b A1: BLADE_APPLY
               t0=3006 while HEART_APPLY had n_targets=0). */
            int self_id = activating >= 0 ? activating : g->activating_card;
            if(self_id < 0 && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                self_id = g->queue.entries[g->queue.cur].card_id;
            if(self_id >= 0) out->heart[out->n_heart++]=self_id;
        } else {
            int lim = (tc>=0 && !is_self_target && tc<RB_MISC_MAX_TARGETS) ? tc : RB_MISC_MAX_TARGETS;
            for(int i=0;i<nc && out->n_heart<lim;i++)
                out->heart[out->n_heart++]=cand[i];
        }
    }

    /* filter_targets_by_heart_colors */
    if(extra_true(e,"filter_targets_by_heart_colors")){
        const char *hc = eff_extra(e,"heart_color");
        if(hc){
            const char *cols[1]={hc};
            int keep=0;
            for(int i=0;i<out->n_heart;i++){
                int cid=out->heart[i];
                int ok = extra_true(e,"require_all_heart_colors")
                       ? rb_card_matches_all_heart_colors(cid,cols,1)
                       : rb_card_matches_heart_colors(cid,cols,1);
                if(ok) out->heart[keep++]=cid;
            }
            out->n_heart=keep;
        }
    }
}

/* Non-consuming read of the changed_state latch (defined in rules.c; the
   consuming twin is declared further down). */
int rb_rules_peek_changed_state_members(GameState *g, int *out, int max);

/* Create a target-selection choice when target_count > matching candidates.
   Returns 1 when a choice was created (caller must stop processing).
   Rule 9.6.3: a 「〜選び」/「〜選ぶ」 instruction chooses its targets at that
   point of resolution; 9.6.3.1: a specified number is chosen when possible. */
static int try_create_target_selection_choice(GameState *g, int actor,
        const AbilityEffect *e, int kind, int who,
        int is_self_target, int per_unit, int exclude_self_id){
    int tc = extra_int(e,"target_count",-1);
    int distinct = e->distinct_flag || extra_true(e,"distinct");
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[TGT_GUARD] tc=%d self=%d pu=%d kind=%d nsel=%d dist=%d tse=%p\n",
                tc, is_self_target, per_unit, kind, g->n_selected_cards, distinct,
                (void *)g->queue.target_selection_eff);
    if(tc<0 || is_self_target || per_unit || kind==RB_RES_OTHER) return 0;
    if(g->queue.target_selection_eff) return 0;
    /* Rust's guard is `selected_for_current.is_empty() || distinct`
       (target.rs:309-315): the selection made by the CURRENT effect, not the
       whole selection. The C relay that change_state writes into selected_cards
       (state.c, for target_from_selection consumers) is not the current
       effect's selection, and it made this guard refuse to prompt -- the
       activating member was then used as the only target. The latch that
       records those change_state members identifies the relay exactly. */
    int nsel_eff = g->n_selected_cards;
    if (nsel_eff > 0) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, changed, 64);
        if (!changed) return 0;
#else
        int changed[64];
#endif
        int nch = rb_rules_peek_changed_state_members(g, changed, 64);
        if (nch > 0) {
            int all_relay = 1;
            for (int i = 0; i < g->n_selected_cards; i++) {
                int hit = 0;
                for (int k = 0; k < nch; k++)
                    if (changed[k] == g->selected_cards[i]) { hit = 1; break; }
                if (!hit) { all_relay = 0; break; }
            }
            if (all_relay) nsel_eff = 0;
        }
    }
    if(!(nsel_eff==0 || distinct)) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cand, RB_MISC_MAX_TARGETS);
    if (!cand) return 0;
#else
    int cand[RB_MISC_MAX_TARGETS];
#endif
    int nc = collect_stage_candidates(g,who,e,exclude_self_id,
                                      nsel_eff>0 && !extra_true(e,"same_name"),
                                      cand, RB_MISC_MAX_TARGETS);
    /* The prompt's pool is the same CardFilter the effect resolves against, so
       the heart-colour narrowing must apply HERE too (target.rs candidate
       collection). Without it Izumi's 「heart06 を持つメンバー1人」 offered
       members with no heart06 at all, and the answer could then only fall back
       to the activator. */
    if(extra_true(e,"filter_targets_by_heart_colors")){
        const char *hc = eff_extra(e,"heart_color");
        if(hc){
            const char *cols[1]={hc};
            int keep=0;
            for(int i=0;i<nc;i++){
                int ok = extra_true(e,"require_all_heart_colors")
                       ? rb_card_matches_all_heart_colors(cand[i],cols,1)
                       : rb_card_matches_heart_colors(cand[i],cols,1);
                if(ok) cand[keep++]=cand[i];
            }
            nc=keep;
        }
    }
    /* target.rs:378-392 -- group_reference "same_group_name" narrows the
       target candidates to members sharing the group of the first card the
       cost discarded (`selection.moved_cards.first()`). The group is the
       DERIVED one (rb_card_group_name, card_binary.rs:153-174): cards.bin
       stores an empty group field for every record, so reading the stored
       index would filter against "". */
    {
        const char *gref = eff_extra(e, "group_reference");
        if(gref && !strcmp(gref, "same_group_name") && g->n_recently_moved > 0){
            const char *ref_group = rb_card_group_name(g->recently_moved[0]);
            if(ref_group && *ref_group){
                int keep = 0;
                for(int i = 0; i < nc; i++)
                    if(rb_card_matches_group_str(cand[i], ref_group))
                        cand[keep++] = cand[i];
                nc = keep;
            }
        }
    }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[TGT_SEL] tc=%d nc=%d group='%s' ct='%s' who=%d act=%d cand0=%d\n",
                tc, nc, eff_extra(e,"group_names") ? eff_extra(e,"group_names") : "-",
                e->card_type_field[0] ? e->card_type_field : "-", who,
                s_activating_card, nc > 0 ? cand[0] : -1);
    if(nc <= tc) return 0;
    const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage", ctype, tc, 0, NULL);
    /* Rust's SelectCard carries filtered_indices (the candidate stage
       slots); without them the prompt listed no candidates at all. */
    {
        const RbPlayer *P = &g->p[who];
        for (int i = 0; i < nc; i++)
            for (int q = 0; q < RB_STAGE_SIZE; q++)
                if (P->stage[q] == cand[i] &&
                    g->queue.pending.n_filtered_indices < RB_STAGE_SIZE)
                    g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = q;
    }
    rb_queue_pause_for_choice(g, &g->queue.pending);
    /* target.rs:364 `.group(effect.group_name().map(|s| s.to_string()))` — ONE
       name, `group_names.first()`. The candidate scan just above is the
       any-of-list shape; the value stamped onto the Choice is not. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(char, grpbuf, 128);
    if (!grpbuf) return 0;
#else
    char grpbuf[128];
#endif
    const char *group = misc_group_name_first(eff_extra(e, "group_names"),
                                              grpbuf, 128);
    if(group) strncpy(g->queue.pending.filter_group, group, sizeof(g->queue.pending.filter_group)-1);
    g->queue.pending.filter_heart = -1;
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
    g->queue.target_selection_eff = rb_effect_deep_clone(e);
    if (!g->queue.target_selection_eff) return 0;
    g->queue.resume_mode = 0;
    g->queue.resume_actor = actor;
    g->queue.resume_host  = s_activating_card;
    return 1;
}

/* Apply blade modifiers to resolved targets; register revert data if temporary. */
static void apply_blade_resource(GameState *g, const AbilityEffect *e, int kind,
        int who, const int *targets, int n_targets,
        int activating, int is_all, int dur, int final_count, int blades_to_add,
        const char *ability_text){
    if(kind != RB_RES_BLADE) return;
    const char *ctype  = (e && e->card_type_field[0]) ? e->card_type_field : NULL;
    const char *group  = eff_extra(e,"group_names");
    const char *chars  = eff_extra(e,"characters");
    const char *pos    = eff_extra(e,"position");
    const char *timing = eff_extra(e,"timing_condition");
    if(n_targets==0){
        if(is_all && !group && !ctype && !chars && !timing && !pos){
            RbPlayer *P=&g->p[who];
            for(int q=0;q<RB_STAGE_SIZE;q++){
                int cid=P->stage[q];
                if(cid==RB_EMPTY_SLOT) continue;
                grant_blade(g,cid,blades_to_add,ability_text);
                push_temporary_effect(g,cid,dur,blades_to_add,NULL);
            }
        } else if(pos){
            int idx=rb_stage_position_index(pos);
            int cid=(idx>=0)?g->p[who].stage[idx]:RB_EMPTY_SLOT;
            if(cid!=RB_EMPTY_SLOT){
                grant_blade(g,cid,blades_to_add,ability_text);
                push_temporary_effect(g,cid,dur,blades_to_add,NULL);
            }
        } else if(extra_int(e,"target_count",-1)<0 && !extra_true(e,"exclude_self")){
            grant_blade(g,activating,blades_to_add,ability_text);
            push_temporary_effect(g,activating,dur,blades_to_add,NULL);
        }
        return;
    }
    int lim = n_targets;
    if(!(g->n_selected_cards>0 && !e->source) && !is_all && final_count<n_targets)
        lim = final_count;
    fprintf(stderr, "[BLADE_APPLY] activating=%d n_targets=%d final=%d lim=%d t0=%d t1=%d is_all=%d\n",
            activating, n_targets, final_count, lim,
            n_targets>0?targets[0]:-1, n_targets>1?targets[1]:-1, is_all);
    for(int i=0;i<lim;i++){
        grant_blade(g,targets[i],blades_to_add,ability_text);
        push_temporary_effect(g,targets[i],dur,blades_to_add,NULL);
    }
}

/* Apply heart modifiers to resolved targets; return effect_data for temp cleanup. */
static void apply_heart_resource(GameState *g, const AbilityEffect *e, int kind,
        int who, const int *targets, int n_targets,
        int activating, int is_self_target, int is_all,
        int dur, int is_negative,
        const int *colors, const int *counts, int n_dist, int final_count,
        const char *ability_text){
    if(kind != RB_RES_HEART) return;
    const char *pos = eff_extra(e,"position");
    int tc = extra_int(e,"target_count",-1);
    fprintf(stderr, "[HEART_APPLY] n_targets=%d final=%d tc=%d t0=%d t1=%d is_self=%d is_all=%d n_dist=%d\n",
            n_targets, final_count, tc, n_targets>0?targets[0]:-1, n_targets>1?targets[1]:-1,
            is_self_target, is_all, n_dist);
    if(n_targets==0){
        if(pos){
            int idx=rb_stage_position_index(pos);
            int cid=(idx>=0)?g->p[who].stage[idx]:RB_EMPTY_SLOT;
            if(cid!=RB_EMPTY_SLOT)
                apply_heart_to_card(g,cid,colors,counts,n_dist,is_negative,dur,ability_text);
        } else if(tc<0 && !extra_true(e,"exclude_self")){
            /* resource.rs:1602-1621 -- the self fallback is `blade_targets
               empty && target_count none && !exclude_self`. An effect that
               excludes its own activator never falls back to it, whatever its
               `target` names. */
            apply_heart_to_card(g,activating,colors,counts,n_dist,is_negative,dur,ability_text);
        }
        return;
    }
    if(is_self_target){
        apply_heart_to_card(g,activating,colors,counts,n_dist,is_negative,dur,ability_text);
        return;
    }
    int lim = (is_all || extra_true(e,"multiple_targets")) ? n_targets
            : (final_count < n_targets ? final_count : n_targets);
    for(int i=0;i<lim;i++)
        apply_heart_to_card(g,targets[i],colors,counts,n_dist,is_negative,dur,ability_text);
}

/* Rust `card_matches_characters(&card_db, tid, effect.characters_any())`
   (resource.rs:668-671), applied with the SAME rule this file already uses for
   every other `characters` filter (misc.c:374-377): the decoded `characters` is
   one comma-joined extra, so it is handed to rb_card_matches_characters whole.
   That is deliberately NOT a split-and-accept-any compare -- see the note at
   misc.c:355-372: switching this class of filter to any-of-list made 5 cases in
   parity_gain_delta / parity_blades2 RED in the file-isolated A/B, because those
   suites pin a REJECTION that depends on the whole-CSV compare. util.c's matcher
   is a loose port for that reason and is not this change's to fix.
   `characters_any()` is None when the field is absent and util.rs's matcher
   treats None as "no restriction", which the caller expresses by not calling. */
static int misc_card_matches_character_csv(int cid, const char *csv)
{
    if(!csv || !*csv) return 1;
    const char *names[1];
    names[0] = csv;
    return rb_card_matches_characters(cid, names, 1);
}

/* ─────────────────────── h_gain_heart_colors_from_selected_card ─────────────────
   Rust resource.rs:648-736 `gain_heart_colors_from_selected_card`. Three
   differences from the version that stood here, each transcribed:

   1. THE TARGET SET IS FILTERED. resource.rs:658-675:
          let target_ids: Vec<i16> = {
              let target_str = effect.target_name().to_string();
              let player = gs.resolve_target_player_mut(&target_str);
              player.stage.stage.iter().cloned()
                  .filter(|&tid| tid != -1
                      && crate::ability::util::card_matches_characters(
                             &card_db, tid, effect.characters_any().map(|v| &**v)))
                  .collect()
          };
      The C looped over EVERY stage slot, so a 「〜のカードに」 narrowing on the
      effect was ignored and hearts went to members the cost did not name.

   2. THE COLOURS ARE DEDUPED. resource.rs:694 iterates
      `base_heart.hearts.keys()` -- a MAP, so each distinct base-heart colour is
      visited once. The C iterated the base-slice positions, so a print carrying
      the same colour twice in its base slice was credited twice.

   3. THE TRACE SOURCE IS THE TARGET CARD, NOT THE ACTIVATING CARD.
      resource.rs:701-708:
          gs.mods.add_heart_modifier_with_trace(
              target_id, color, 1, &mut gs.ability_applications,
              target_id,          // <- source, unlike every other grant site
              &effect.text,
          );
      grant_heart_distribution passes `gs.activating_card.unwrap_or(-1)` here, so
      this site cannot go through apply_heart_to_card; it calls the traced twin
      directly. That is also what closes the heart half of E13, whose two
      gain_heart sites were recorded as "no C counterpart function at all" in
      src/core/modifiers.c:391-393 -- the functions are right here; what was
      missing was the traced write.

   REACHABILITY: `gain_resource heart_colors_from_selected_card` is carried by
   1 of the 3465 decoded effect nodes. */
static int h_gain_heart_colors_from_selected_card(GameState *g, int actor,
                                                   const AbilityEffect *e){
    int who = misc_target_player(actor,e);
    RbPlayer *P=&g->p[who];
    int dur = duration_is_temporary(e) ? effect_duration(e) : RB_TEMP_PERM;
    if(g->n_selected_cards==0) return 1;
    int selected = g->selected_cards[0];
    Card sc;
    if(!rb_decode_card_by_index((uint32_t)selected,&sc)) return 1;
    /* resource.rs:658-675 -- the target stage, narrowed by `characters`. */
    const char *chars = eff_extra(e,"characters");
    int target_ids[RB_STAGE_SIZE];
    int n_targets = 0;
    for(int q=0;q<RB_STAGE_SIZE;q++){
        int tid=P->stage[q];
        if(tid==RB_EMPTY_SLOT) continue;
        if(chars && *chars && !misc_card_matches_character_csv(tid, chars)) continue;
        target_ids[n_targets++] = tid;
    }
    /* resource.rs:692-731 -- `base_heart.hearts.keys()`: each DISTINCT base
     * colour once, applied to every target. */
    int seen[8]; int n_seen = 0;
    for(int h=0; h<sc.n_hearts && h<sc.num_base; h++){
        int color = sc.heart_color[h];
        if(color<0 || color>7) continue;
        int dup=0;
        for(int k=0;k<n_seen;k++) if(seen[k]==color){dup=1;break;}
        if(dup) continue;
        if(n_seen<8) seen[n_seen++]=color;
        for(int q=0;q<n_targets;q++){
            int tid = target_ids[q];
            /* source = the TARGET card (resource.rs:705), unlike every other
             * grant site, which attributes to gs.activating_card. */
            rb_mods_add_heart_with_trace(&g->mods, tid, color, 1, tid, e->text);
        }
    }
    if(dur != RB_TEMP_PERM && n_targets > 0){
        /* The revert ledger: one entry per credited card. resource.rs:715-729
         * pushes a `live_end` temporary EFFECT per (target, colour); the C's
         * carrier is the temp-effect array apply_heart_to_card fills, and this
         * effect's duration decides whether a revert is registered at all. */
        for(int q=0;q<n_targets;q++)
            push_temporary_effect(g, target_ids[q], dur, 0, NULL);
    }
    rb_free_card(&sc);
    return 1;
}

/* ─────────────────────── h_gain_heart_all_type ─────────────────────────────────
   Rule 2.1.1.2 / 8.3.16.1.1: the colourless heart icon is one heart of any
   chosen colour at the live check, which is the RB_HEART_ALL slot granted here. */
static int h_gain_heart_all_type(GameState *g, int actor, const AbilityEffect *e){
    int who = misc_target_player(actor,e);
    RbPlayer *P=&g->p[who];
    const char *pos = eff_extra(e,"position");
    int card_id=-1;
    /* A resolution WATCHER (each_time) grants to the member whose ability just
       resolved, not to the first card on that player's stage. Rust carries it
       as the trigger's member id; the C enqueue stores it in
       triggering_member_id. Measured R9: Victory Road's all-heart went to the
       stage-0 filler because the arm below takes the first non-empty slot. */
    int watch_member = -1;
    {
        const char *ttype = eff_extra(e,"trigger_type");
        if(ttype && !strcmp(ttype,"each_time") &&
           g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            watch_member = g->queue.entries[g->queue.cur].triggering_member_id;
    }
    if(pos){
        int idx=rb_stage_position_index(pos);
        if(idx>=0 && P->stage[idx]!=RB_EMPTY_SLOT) card_id=P->stage[idx];
    } else if(watch_member >= 0){
        card_id = watch_member;
    } else if(e->target && *e->target){
        for(int q=0;q<RB_STAGE_SIZE;q++)
            if(P->stage[q]!=RB_EMPTY_SLOT){ card_id=P->stage[q]; break; }
    }
    if(getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[ALL_HEART] cur=%d n=%d watch_member=%d card_id=%d act=%d pos=%s\n",
                g->queue.cur, g->queue.n_entries, watch_member, card_id,
                s_activating_card, pos ? pos : "-");
    if(card_id<0) card_id=s_activating_card;
    if(card_id<0) return 1;
    int amount = e->count>0 ? e->count : 1;
    /* push_temporary_effect copies EIGHT int heart slots, so the revert ledger
     * entry needs an 8-wide array even though only the All slot is set. */
    int heart[8]; memset(heart,0,sizeof heart);
    heart[RB_HEART_ALL] = amount;
    /* resource.rs:721 (gain_heart(All)) attributes the application to the
     * RESOLVED CARD, not to gs.activating_card, so this one goes straight to the
     * traced twin rather than through apply_heart_to_card. */
    rb_mods_add_heart_with_trace(&g->mods, card_id, RB_HEART_ALL, amount,
                                 card_id, e->text);
    push_temporary_effect(g, card_id,
                          duration_is_temporary(e)?effect_duration(e):RB_TEMP_PERM,
                          0, heart);
    return 1;
}

/* ─────────────────────── h_bp6_pattern ──────────────────────────────────────── */
static int h_bp6_pattern(GameState *g, int actor, const AbilityEffect *e){
    (void)actor;
    const char *res  = eff_extra(e,"resource");
    int per_unit     = (e->per_unit>0) || extra_true(e,"per_unit");
    const char *put  = eff_extra(e,"per_unit_type");
    int multi        = extra_true(e,"multiple_targets");
    if(!(res && !strcmp(res,"heart") && per_unit && put && !strcmp(put,"discard") && multi))
        return 0;
    int activating = s_activating_card;
    if(activating<0) return 1;
    int distinct[8]; int nd=0;
    for(int i=0;i<g->n_recently_moved;i++){
        int cid=g->recently_moved[i];
        Card c;
        if(!rb_decode_card_by_index((uint32_t)cid,&c)) continue;
        for(int h=0; h<c.n_hearts && h<c.num_base; h++){
            int col=c.heart_color[h];
            if(col<0 || col>7) continue;
            int seen=0;
            for(int j=0;j<nd;j++) if(distinct[j]==col){seen=1;break;}
            if(!seen && nd<8) distinct[nd++]=col;
        }
        rb_free_card(&c);
    }
    int dur = duration_is_temporary(e)?effect_duration(e):RB_TEMP_PERM;
    for(int i=0;i<nd;i++){
        int amt=1;
        /* resource.rs:332-340 (the BP6 distinct-colour branch) attributes the
         * application to gs.activating_card and pushes BOTH a traced heart
         * modifier and a `heart_bonus` ability application, so this site is the
         * traced writer rather than the untraced apply_heart_to_card. */
        rb_mods_add_heart_with_trace(&g->mods, activating, distinct[i], amt,
                                     g->activating_card, e->text);
        push_temporary_effect(g, activating, dur, 0, NULL);
    }
    return 1;
}

/* ─────────────────────── h_gain_resource ────────────────────────────────────── */
static int h_gain_resource(GameState *g, int actor, const AbilityEffect *e){
    /* Special heart shapes first */
    const char *res = eff_extra(e,"resource");
    if(res && !strcmp(res,"heart") && extra_true(e,"heart_colors_from_selected_card"))
        return h_gain_heart_colors_from_selected_card(g,actor,e);
    if(res && !strcmp(res,"heart") && rb_is_all_heart_type(e))
        return h_gain_heart_all_type(g,actor,e);
    if(h_bp6_pattern(g,actor,e)) return 1;
    if(res && !strcmp(res,"surplus_heart")){
        rb_effect_gain_surplus_heart(g,actor,e);
        return 1;
    }

    int kind = resource_kind(res);
    int who  = misc_target_player(actor,e);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[GAIN_WHO] actor=%d target=%s who=%d res=%s count=%d\n",
                actor, e->target ? e->target : "-", who, res ? res : "-", e->count);
    RbPlayer *P=&g->p[who];

    /* ResourceKind::Other — Rust misc.rs:25-40 classifies every resource that
       is not "blade"/"heart" as Other, and the two appliers that follow bail
       out immediately for it (`if kind != ResourceKind::Blade` at
       misc.rs:1004, `if kind != ResourceKind::Heart` at misc.rs:1059). An
       effect with no/unknown `resource` therefore grants NOTHING and only
       writes its rule-log line. This used to be an invented branch that
       credited `count` ENERGY to the target player, which silently
       mis-granted energy whenever the decoder failed to supply `resource`
       (it granted it for any unrecognised resource string too). Keep the
       no-op, but make it loud instead of silent. */
    if(kind==RB_RES_OTHER)
        fprintf(stderr,
            "[GAIN_RESOURCE] NO-OP: gain_resource with resource=%s (count=%d) "
            "matches no resource kind; Rust grants nothing "
            "(misc.rs:648,1004,1059)\n",
            res ? res : "<absent>", e->count);

    int count       = extra_int(e,"resource_icon_count", e->count>0 ? e->count : 1);
    int per_unit    = (e->per_unit>0) || extra_true(e,"per_unit");
    const char *per_unit_type = eff_extra(e,"per_unit_type");
    int is_self_target = e->self_target_field[0] && !strcmp(e->self_target_field,"true");
    int activating  = s_activating_card;
    int exclude_self_id = extra_true(e,"exclude_self") ? activating : -1;
    const char *sign = eff_extra(e,"sign");
    int is_negative = sign && !strcmp(sign,"negative");
    int dur = duration_is_temporary(e) ? effect_duration(e) : RB_TEMP_PERM;
    const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;
    int tc = extra_int(e,"target_count",-1);
    int distinct = e->distinct_flag || extra_true(e,"distinct");
    int player_target = e->target && (!strcmp(e->target,"self")||!strcmp(e->target,"opponent"));
    int is_member_ct = ctype && !strcmp(ctype,"member_card");
    int is_all = extra_true(e,"all")
              || (!e->source && is_member_ct && player_target && !is_self_target
                  && !eff_extra(e,"exclude_self") && tc<0)
              || (is_member_ct && player_target && tc<0 && !distinct);

    if(try_create_target_selection_choice(g,actor,e,kind,who,is_self_target,
                                          per_unit,exclude_self_id))
        return 1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(GainTargets, t_heap);
    if (!t_heap) return 0;
#define t (*t_heap)
#else
    GainTargets t;
#endif
    resolve_gain_resource_targets(g,who,e,kind,count,per_unit,per_unit_type,
                                  is_all,is_self_target,exclude_self_id,
                                  activating,&t);

    /* Store picked ids when target_count/distinct is set. */
    if(tc>=0 || distinct){
        const int *picked = (kind==RB_RES_BLADE)?t.blade:t.heart;
        int np = (kind==RB_RES_BLADE)?t.n_blade:t.n_heart;
        for(int i=0;i<np;i++)
            if(!is_selected_card(g,picked[i]) && g->n_selected_cards<RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++]=picked[i];
    }

    int final_count    = t.final_count;
    int blades_to_add  = is_negative ? -final_count : final_count;

    /* Heart distribution. Rust misc.rs:932-946: for a plain `resource=heart`
       grant that names a fixed set of colors and has enough hearts to cover
       them, the count is split across every listed color
       (`heart_gain_per_entry`) instead of being piled onto a single one.
       `heart_selection` and every other shape keep the single-color
       `vec![(heart_color_val, final_count)]` fallback. */
    int colors[8];
    int counts[8];
    int n_dist = 1;
    /* apply_heart_to_card writes mods heart slots = 8-bucket space, so narrow
       the RAW parsed colour (b_all -> 0, all -> 7, orange -> 8 dropped). */
    colors[0] = t.heart_color>=0 ? rb_heart_index(t.heart_color) : RB_HEART_ALL;
    counts[0] = final_count;
    {
        int fixed[8];
        int n_fixed = 0;
        if(res && !strcmp(res,"heart") && !extra_true(e,"heart_selection"))
            n_fixed = split_heart_colors(eff_extra(e,"heart_colors"), fixed, 8);
        if(n_fixed > 0 && final_count >= n_fixed){
            int per = rb_heart_gain_per_entry(final_count, n_fixed);
            if(per > 0){
                for(int i=0;i<n_fixed;i++){ colors[i]=rb_heart_index(fixed[i]); counts[i]=per; }
                n_dist = n_fixed;
            }
        }
    }

    /* is_self_target: activating card only */
    if(is_self_target && activating>=0){
        int on_stage=0;
        for(int q=0;q<RB_STAGE_SIZE;q++) if(P->stage[q]==activating){on_stage=1;break;}
        if(!on_stage) return 0;
        if(kind==RB_RES_BLADE){
            grant_blade(g,activating,blades_to_add,e->text);
            push_temporary_effect(g,activating,dur,blades_to_add,NULL);
        } else {
            apply_heart_to_card(g,activating,colors,counts,n_dist,is_negative,dur,e->text);
        }
        g->queue.selected_heart_color=-1;
        rb_rules_set_conditional_choice(g, NULL);
        rule_log_activated(g,activating,"[[log_gain_resource]]");
        return 1;
    }

    /* group_reference="same_group_name": restrict heart targets */
    if(extra_true(e,"group_reference")){
        const char *gref=eff_extra(e,"group_reference");
        if(gref && !strcmp(gref,"same_group_name") && g->n_recently_moved>0){
            /* The DERIVED group (rb_card_group_name, card_binary.rs:153-174):
               cards.bin leaves the stored group field empty, so reading
               rc.group_idx here yielded "" and this filter never narrowed. */
            char ref_group[64]; ref_group[0]=0;
            const char *gs = rb_card_group_name(g->recently_moved[0]);
            if(gs && *gs) strncpy(ref_group,gs,sizeof ref_group-1);
            if(ref_group[0]){
                int keep=0;
                for(int i=0;i<t.n_heart;i++)
                    if(rb_card_matches_group_str(t.heart[i],ref_group))
                        t.heart[keep++]=t.heart[i];
                t.n_heart=keep;
            }
        }
    }

    if (extra_true(e, "same_name"))
        fprintf(stderr, "[GAIN_APPLY] kind=%d n_blade=%d blade0=%d n_heart=%d heart0=%d sel0=%d nsel=%d\n",
                kind, t.n_blade, t.n_blade > 0 ? t.blade[0] : -1,
                t.n_heart, t.n_heart > 0 ? t.heart[0] : -1,
                g->n_selected_cards > 0 ? g->selected_cards[0] : -1, g->n_selected_cards);
    apply_blade_resource(g,e,kind,who,t.blade,t.n_blade,activating,is_all,dur,
                          final_count,blades_to_add,e->text);

    apply_heart_resource(g,e,kind,who,t.heart,t.n_heart,activating,is_self_target,
                         is_all,dur,is_negative,colors,counts,n_dist,final_count,e->text);

    g->queue.selected_heart_color=-1;
    rb_rules_set_conditional_choice(g, NULL);
    if(dur==RB_TEMP_PERM) rb_recalc_constants(g);
    rule_log_activated(g,activating,"[[log_gain_resource]]");
#ifdef RB_PROFILE_TIGHT
#undef t
#endif
    return 1;
}

/* ─────────────────────── h_pay_energy ─────────────────────────────────────────
   Rule 5.9.1: paying energy turns one active energy card in the energy zone to
   wait per icon; 9.4.3: an energy icon in a cost means exactly that payment. */
static int h_pay_energy(GameState *g, int actor, const AbilityEffect *e){
    /* energy.rs:572-578 -- the count: a DynamicCount WINS; otherwise the
       printed energy_count, then count (`count_or(0)`, never floored to 1).
       The old body keyed the dynamic branch on an extra literally named
       "dynamic_count" (the decoder never emits it -- it stores reference /
       count_type), then OVERRODE whatever it had with energy_count. Measured:
       PL!N-bp5-003-R's pay_energy is reference=selected_card_score with
       energy_count=1, so a score-2 live was charged 1, and a score-0 live was
       charged 1 as well (the `: 1` floor) instead of 0. */
    int count;
    if (rb_effect_has_dynamic_count(e)) {
        count = rb_effect_count(g, actor, s_activating_card, e, g->last_draw_count);
    } else {
        int ec = extra_int(e, "energy_count", -1);
        count = (ec >= 0) ? ec : (e->count > 0 ? e->count : 0);
    }
    /* resolver.rs:1693-1708 + card/effect.rs:751-758 -- a pay_energy step
       carrying cost_reduction_per_group is charged
       `printed - per_group x distinct stage groups`. Rust materialises this in
       adjusted_cost_after_modify BEFORE execute_pay_energy ever reads
       energy_count, so the amount that reaches the gate is already reduced.
       The C's inline activation path runs the cost child through this handler
       with the RAW count, so the fold has to happen here too or a 2-group
       activation is offered at 2E and charged the printed 4E
       (parity_cost_discount g_reduction_charges_effective_cost). */
    if (e->cost_reduction_per_group > 0) {
        int groups = rb_distinct_stage_groups(g, actor);
        count = rb_effective_activation_cost_for(g, actor, e, groups);
    }

    if(extra_true(e,"optional") || e->is_optional){
        RbPlayer *P=&g->p[actor];
        if (getenv("RB_COST_DEBUG"))
            fprintf(stderr, "[PAY_ENERGY_OPT] count=%d active=%d selected=%d\n",
                    count, rb_energy_active_count(P), g->n_selected_cards);
        if(rb_energy_active_count(P) < count){
            /* energy.rs:581-587 -- insufficient energy: cancel the remaining
               commands and clear the parked batch, so neither a gate nor the
               rest of the sequence runs (the old body returned 1 and the owned
               tail -- the gated move -- still executed). */
            g->queue.cancel_remaining_commands = 1;
            rb_queue_take_pending_actions(g);
            return 1;
        }
        /* energy.rs:589 -- remember the amount; it is settled on the ANSWER
           (handlers.rs:2193-2215 settle_optional_energy_prepayment), because
           the gate's pay arm finds no entry cost for an effect-level step. */
        rb_cost_set_pending_energy_payment(count);
        rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,count,1,"pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
        return 1;
    }
    if(count>0){
        RbPlayer *P=&g->p[actor];
        rb_energy_pay(P,count);
        rb_recalc_constants(g);
    }
    if(s_activating_card>=0){
        char label[64];
        snprintf(label,sizeof label,"%dエネルギー支払",count);
        rule_log_activated(g,s_activating_card,label);
    }
    return 1;
}

/* ─────────────────────── h_discard_until_count ────────────────────────────────
   Rule 9.6.3.1: the specified number must be chosen when possible -- the prompt
   asks for exactly the excess (hand size - target); 4.11.2/4.12: the cards leave
   the private hand for the public waitroom. */
static int both_master(const GameState *g, int actor); /* defined below */
static int h_discard_until_count(GameState *g, int actor, const AbilityEffect *e){
    int target = extra_int(e,"target_count", e->count>=0 ? e->count : 0);
    const char *tgt = e->target ? e->target : "self";
    /* Rule 9.8 / Q158: handle_both_targets splits `both` into target
       self/opponent BEFORE dispatch, so each arm must resolve its seat from the
       ability MASTER exactly as Rust's try_resolve_target_player_mut
       (core/game_state/abilities/mod.rs:680-694 via resolve_target_seat
       :658-675) does. The answering `actor` is the choice maker the queue
       parks, not the master. The old `who = actor` read the self arm's seat for
       the opponent arm too: PL!HS-bp8-003-P's 登場 discarded four cards from
       its controller's hand (two prompts, both over p1) and left the opponent's
       eight untouched. */
    int master = both_master(g, actor);
    int who;
    if (!strcmp(tgt,"opponent")) who = master ^ 1;
    else if (!strcmp(tgt,"self")) who = master;
    else who = actor;
    RbPlayer *P=&g->p[who];
    int cur = P->hand.n;
    if(cur <= target) return 1;
    int to_discard = cur - target;
    const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;
    rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"hand",ctype,to_discard,0,"hand");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_discard_until]]");
    return 1;
}

/* ─────────────────────── h_restriction ──────────────────────────────────────── */
/* Q280's victim list. rules.c owns the `changed_state_members` latch and has
 * this exact arm in its copy of the restriction body
 * (src/ability/effects/rules.c, rb_rules_execute_restriction):
 *     -- Q280: the restriction's victims are the cards THIS ability just
 *        moved, not the card that owns the ability. changed_state_members
 *        takes precedence: it was populated most recently by this
 *        ability's own steps and no move-based flow touches it. --
 *     if (st->n_changed_state_members > 0) { ...use it, then clear it... }
 *
 * That copy has ZERO callers -- executor.c's `restriction` arm routes to THIS
 * one -- so the arm the checklist found was the incomplete twin's twin. It was
 * added here to match, and `rb_rules_take_changed_state_members` exists because
 * RbRulesState is rules.c's file-static typedef and this file cannot name the
 * field. Keeping it a two-call read-then-clear (rather than exposing the struct)
 * is what preserves the Rust consume-once semantics. */
int rb_rules_take_changed_state_members(GameState *g, int *out, int max);
/* Non-consuming read of the same latch, for the target-selection guard below:
   it must distinguish the current effect's own selection from the
   change_state -> selected_cards relay without clearing the latch. */
int rb_rules_peek_changed_state_members(GameState *g, int *out, int max);
/* O3 -- the wait_immune arm, the same two-file split as the pair above. Rust has
 * ONE restriction handler (engine/src/ability/effects/restriction.rs:26
 * `execute_restriction`) which records both `wait_immune_members` and
 * `cannot_activate_members`; the C has two, and this file's is the one that runs
 * (executor.c:370, triggers.c:1207). The rules.c twin recorded the wait-immune
 * list and nothing on the live path did, so rb_rules_is_wait_immune (rules.c,
 * called from state.c:391 and :492) always answered "not immune" and the two
 * candidate filters there never removed anything. See the full measurement and
 * the reason the cannot_activate arm is NOT lifted in rules.c's own comment. */
void rb_rules_record_wait_immune_by_effect(GameState *g, const AbilityEffect *e);
/* The cannot_live twin, in rules.c (defined at rules.c:2426, declared for
 * rb_rules_execute_restriction at rules.c:1883 and called there at :1967).
 * h_restriction below is the SECOND handler for the same wire effect -- the
 * C carries two, exactly as it does for wait_immune (rules.c:2322 vs this
 * file's :1167) -- and it pushes the prohibition WITHOUT the rules.c latch, so
 * g->rules.cannot_live_players stayed at its memset value on every path that
 * arrives through h_restriction and rb_rules_cannot_live_player answered "may
 * live". REACHABILITY, measured over the corpus: 2 abilities carry
 * restriction_type "cannot_live", both target "self" -- PL!SP-bp1-001-{P,R}
 * (澁谷かのん, 常時) and PL!HS-bp2-014-N (大沢瑠璃乃, 登場) -- and both reach
 * h_restriction, whose `rtype` lookup already matched the string.
 *
 * Declared here for the same reason as its wait_immune sibling directly above:
 * neither is in include/rabuka.h, and the definition is in rules.c. */
void rb_rules_record_cannot_live_by_effect(GameState *g, int actor, const AbilityEffect *e);
/* rules.c's own RB_RULES_MOVED_CAP (rules.c:49), repeated rather than copied:
 * the latch there is bounded by 16 and this buffer must not be smaller. */
#define MISC_CHANGED_STATE_MEMBERS_CAP 16

/* ─────────────────────── h_restriction ────────────────────────────────────────
   Rust restriction.rs:26 execute_restriction.
   Rule 1.3.3: a prohibition always beats an instruction to act, which is the
   premise of every arm below (the prohibition list and the cannot_* flags).

   THE HANDLER FAMILY IS TRIPLICATED and this file's copy is the one that runs:
     1. misc.c h_restriction           -- LIVE (executor.c:370, triggers.c:1207)
     2. rules.c rb_rules_execute_restriction -- 0 callers
     3. (the C's restriction engine tests) -- fixtures, not a handler
   The three are NOT interchangeable, so delegating 1 to 2 would change
   behaviour: 2 records `st->wait_immune` per member with the blade-limit filter
   (:1881-1924) and `st->cannot_activate_members` (:1870), while 1 records
   `g->cannot_active_cards` (:1055-1060) and none of rules.c's wait_immune list.
   What was safe to lift was the ONE missing arm, and it is now in both.

   Two further differences between this copy and rules.c's, left alone on purpose
   because changing them is a behaviour change no Rust line demands:
     - 1 treats "cannot_activate" as a third spelling of the cannot-active arm;
       2 has only "cannot_activate_by_effect" and "cannot_active".
     - 1 logs through rule_log_activated with s_activating_card; 2 logs through
       r_log_effect with the restriction_type. */
static int h_restriction(GameState *g, int actor, const AbilityEffect *e){
    const char *rtype = eff_extra(e,"restriction_type");
    const char *rdest = eff_extra(e,"restricted_destination");
    if (getenv("RB_WAIT_IMMUNE"))
        fprintf(stderr, "[RESTRICT] h_restriction actor=%d rtype='%s' rdest='%s' target='%s' gn='%s' bl='%s' op='%s'\n",
                actor, rtype ? rtype : "-", rdest ? rdest : "-",
                e->target ? e->target : "-",
                eff_extra(e,"group_names") ? eff_extra(e,"group_names") : "-",
                eff_extra(e,"blade_limit") ? eff_extra(e,"blade_limit") : "-",
                eff_extra(e,"blade_limit_operator") ? eff_extra(e,"blade_limit_operator") : "-");
    /* The old `if(!rtype) rtype = eff_extra(e,"type")` fallback is DEAD twice
       over: `type` is never written to the extras table (vm.c:724-740 consumes
       the wire key "type" into the e->action STRUCT FIELD and `continue`s, so
       no extras row is written), and Rust has no such fallback either --
       restriction.rs:31 reads `restriction_type_any()` alone. */
    if(!rdest && e->destination) rdest = e->destination;
    int delayed = extra_true(e,"delayed");

    /* restriction.rs:46-54: `format!("restriction:{}:{}", restriction_type
       .unwrap_or("unknown"), restricted_destination.unwrap_or(""))` pushed into
       `prohibition_effects`. The C pushed the bare "type:dest" pair, so the
       prefix-matching reader (rb_can_place_card_in_zone -> prohibition_blocks_zone
       in src/core/game_state_abilities.c:552-558, mirroring abilities/mod.rs:1099)
       never saw a Mebius restriction and both live cards were placed. */
    {
        char rprefix[64];
        snprintf(rprefix, sizeof rprefix, "restriction:%s", rtype?rtype:"unknown");
        push_prohibition(g, rprefix, rdest?rdest:"");
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[H_RESTRICTION] g=%p rtype=%s rdest=%s np=%d delayed=%d\n",
                    (void *)g, rtype?rtype:"-", rdest?rdest:"-", g->n_prohibition, delayed);
    }

    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_restriction]]");

    int is_cannot_active = rtype && (!strcmp(rtype,"cannot_activate_by_effect")
                              || !strcmp(rtype,"cannot_active")
                              || !strcmp(rtype,"cannot_activate"));
    if(is_cannot_active){
        int tgt = actor;
        if(e->target && !strcmp(e->target,"opponent")) tgt = actor^1;
        if(delayed){
            /* Q280: prefer the cards THIS ability just changed state over, which
             * takes precedence over the generic recently-moved fallback because
             * the latch was populated by this ability's own steps most recently
             * and no move-based flow touches it. */
            int changed[MISC_CHANGED_STATE_MEMBERS_CAP];
            int n_changed = rb_rules_take_changed_state_members(g, changed,
                                        (int)(sizeof changed / sizeof changed[0]));
            if(n_changed>0){
                for(int i=0;i<n_changed;i++){
                    if(changed[i]>=0)
                        rb_mods_add_delayed_cannot_active(&g->mods,changed[i],1);
                }
                for(int i=0;i<n_changed && g->n_cannot_active_cards<RB_MAX_ZONE;i++)
                    if(changed[i]>=0)
                        g->cannot_active_cards[g->n_cannot_active_cards++]=changed[i];
                return 1;
            }
            int keyed=0;
            for(int i=0;i<g->n_recently_moved;i++){
                int cid=g->recently_moved[i];
                if(cid>=0){ rb_mods_add_delayed_cannot_active(&g->mods,cid,1); keyed=1; }
            }
            if(!keyed && s_activating_card>=0)
                rb_mods_add_delayed_cannot_active(&g->mods,s_activating_card,1);
            for(int i=0;i<g->n_recently_moved && g->n_cannot_active_cards<RB_MAX_ZONE;i++)
                g->cannot_active_cards[g->n_cannot_active_cards++]=g->recently_moved[i];
            if(g->n_cannot_active_cards==0)
                for(int q=0;q<RB_STAGE_SIZE;q++)
                    if(g->p[tgt].stage[q]>=0 && g->n_cannot_active_cards<RB_MAX_ZONE)
                        g->cannot_active_cards[g->n_cannot_active_cards++]=g->p[tgt].stage[q];
        } else {
            g->player_cannot_activate[tgt] = 1;
        }
    }
    if(rtype && !strcmp(rtype,"cannot_live")){
        push_prohibition(g,"cannot_live", e->target?e->target:"self");
        rb_rules_record_cannot_live_by_effect(g, actor, e);
    }
    if(rtype && !strcmp(rtype,"cannot_wait_by_effect")){
        push_prohibition(g,"cannot_wait_by_effect",
                         eff_extra(e,"group_names")?eff_extra(e,"group_names"):"");
        /* ── ORPHANED LOGIC O3: THE MISSING ARM, LIFTED ─────────────────────
           「…は相手の効果によってはウェイトしない」 — Rust's restriction.rs:26
           handler records the CONTROLLER's own matching stage members as
           wait-immune, per member, behind a blade-count filter, into
           `GameState.wait_immune_members` (core/game_state/mod.rs:149).
           engine/src/turn/phases.rs:281 empties that list each round.

           Until now the ONLY producer of that list was rules.c's
           rb_rules_execute_restriction, which has zero callers, while the
           READER is production-wired (rb_rules_is_wait_immune, called from
           src/ability/effects/state.c:391 and :492). So the filter that chooses
           which members an opponent may be forced into WAIT could never remove
           anything -- a check that can never fail, over the 48 of 985 corpus
           abilities that force a member into WAIT from an activated/auto ability.
           The shape that needs it is PL!SP-bp4-011-{P,P＋,R＋,SEC}, the
           blade-count-gated forced wait on the opponent's stage.

           The scan itself lives in rules.c, verbatim, as
           rb_rules_record_wait_immune_by_effect, so the two handlers cannot
           drift -- and it is NOT a delegation: h_restriction stays the live
           handler and keeps the arms the twin does not have (the "cannot_activate"
           third spelling, the s_activating_card logging, the Q280
           changed-state_members victim list). The per-round clear that Rust gets
           at phases.rs:281 is rb_rules_clear_turn_state, called from the
           rollover in src/turn/phase.c.

           WHAT IS DELIBERATELY NOT ADDED HERE: the cannot_activate arm's
           `st->cannot_activate_members` write. Its reader
           rb_rules_cannot_activate_player has zero callers, and the behaviour is
           already live through g->player_cannot_activate below, which
           state.c:235 reads -- so that write would be a dead write. */
        rb_rules_record_wait_immune_by_effect(g, e);
    }
    return 1;
}

/* ─────────────────────── h_re_yell ──────────────────────────────────────────── */
static int h_re_yell(GameState *g, int actor, const AbilityEffect *e){
    /* reyell.rs:23-70 execute_re_yell. `lose_blade_hearts` is READ and only
       LOGGED there (:27, :35-38): the note at :39-44 says the clause
       「そのエールで得たブレードハートを失い」 refers ONLY to the blade hearts the
       discarded yell produced, and that "blade/heart/orientation/recolor buffs on
       stage members MUST remain intact for the re-yell and live success check".
       The C cleared the WHOLE modifier set of every stage member, which wiped the
       〜ライブ終了時まで heart a yell watcher had just granted: MEASURED
       o_sumire_yell_heart06, h6 1 -> 0 inside the same live (MODS_CLEAR_CARD
       cid=3006 right after HEART_POST h6=1). What Rust clears is the OLD YELL:
       the revealed pool and the performer's cheer buffer.
       Rule 8.3.12: a yell moves the top `blade` cards of the main deck into the
       resolution zone; 8.3.13 reads their blade hearts. The cleared pool and
       cheer buffer are that yell's state, not stage modifiers. */
    (void)e;
    rb_clear_revealed_cards(g);
    {
        int *cbuf = (actor == 1) ? g->player2_cheer_revealed_cards
                                : g->player1_cheer_revealed_cards;
        int *ncbuf = (actor == 1) ? &g->n_player2_cheer_revealed_cards
                                 : &g->n_player1_cheer_revealed_cards;
        (void)cbuf;
        *ncbuf = 0;
    }
    g->re_yell_occurred = 1;
    push_prohibition(g,"re_yell","");
    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_re_yell]]");
    return 1;
}

/* ─────────────────────── h_perform_yell ─────────────────────────────────────── */
static int h_perform_yell(GameState *g, int actor, const AbilityEffect *e){
    /* reyell.rs:69 execute_perform_yell is FULLY implemented in
       src/ability/effects/rules.c (rb_rules_execute_perform_yell): it draws the
       re-yell cards, records them in the reveal pool, harvests their
       blade/special icons through the shared helper and executes their draw
       icons. The misc table's copy only summed the LIVE zone's blades into
       re_yell_blade_hearts, so a re-yelled Solitude Rain never drew and a
       re-yelled ALL-blade never landed in the wildcard slot. Delegate to the
       faithful twin instead of keeping a second, partial implementation.
       Rule 8.3.12: a yell reveals `blade` cards; 8.3.13 processes their blade
       hearts; 8.3.15.1.1: each wildcard heart icon may be used as one heart of
       any colour. */
    extern void rb_rules_execute_perform_yell(GameState *g, int actor, const AbilityEffect *e);
    rb_rules_execute_perform_yell(g, actor, e);
    return 1;
}

/* ─────────────────────── h_shuffle ────────────────────────────────────────────
   Rule 5.5: shuffling randomizes the order of the named card group; 5.5.1.2:
   with 0 or 1 card the order does not change but the shuffle still counts as
   performed -- hence the early return for a bag shorter than 2. */
static int h_shuffle(GameState *g, int actor, const AbilityEffect *e){
    const char *zone = e->target && *e->target ? e->target : "deck";
    RbBag *b=NULL;
    if(!strcmp(zone,"hand"))    b=&g->p[actor].hand;
    else if(!strcmp(zone,"deck"))   b=&g->p[actor].deck;
    else if(!strcmp(zone,"energy")) b=&g->p[actor].energy;
    else if(!strcmp(zone,"discard")) b=&g->p[actor].discard;
    if(!b || b->n<2) return 1;
    for(int i=b->n-1;i>0;i--){
        int j=rand()%(i+1);
        int t=b->cards[i]; b->cards[i]=b->cards[j]; b->cards[j]=t;
    }
    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_shuffle]]");
    return 1;
}

/* ─────────────────────── h_reveal (execute_reveal_effect) ─────────────────────
   Rule 4.2.2: revealed cards are in the public state. For the deck source,
   Rule 4.8.2 manages its card order and 4.8.3 moves several cards out one at
   a time -- the pop loop below. */
static int h_reveal(GameState *g, int actor, const AbilityEffect *e){
    /* multiple_targets_any + source=deck_top → reveal_until_chosen_card path */
    if(extra_true(e,"multiple_targets") && e->source && !strcmp(e->source,"deck_top")){
        if(e->is_optional){
            rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,1,"pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
            return 1;
        }
        /* Delegate to reveal_until_target (reads card_type / cost_limit from extras) */
        rb_effect_reveal_until_target(g, actor, (AbilityEffect *)e);
        return 1;
    }
    /* Simple reveal: count cards from source zone into revealed pool */
    int n = e->count>0 ? e->count : extra_int(e,"count",1);
    if(n<=0) n=1;
    RbPlayer *P=&g->p[actor];
    const char *src = e->source ? e->source : "deck";
    RbBag *src_bag = NULL;
    if(!strcmp(src,"deck"))            src_bag=&P->deck;
    else if(!strcmp(src,"hand"))       src_bag=&P->hand;
    else if(!strcmp(src,"energy"))     src_bag=&P->energy;
    else if(!strcmp(src,"discard"))    src_bag=&P->discard;
    if(!src_bag) return 1;
    for(int i=0;i<n && src_bag->n>0 && g->n_revealed<RB_MAX_REVEALED_CARDS;i++){
        int cid=src_bag->cards[--src_bag->n];
        rb_revealed_push(g, cid, RB_REVEAL_ABILITY);
    }
    return 1;
}

/* ─────────────────────── h_reveal_until_chosen_card ─────────────────────────── */
static int h_reveal_until_chosen_card(GameState *g, int actor, const AbilityEffect *e){
    rb_effect_reveal_until_chosen_card(g, actor, (AbilityEffect *)e);
    return 1;
}

/* ─────────────────────── h_activation_restriction ───────────────────────────── */
static int h_activation_restriction(GameState *g, int actor, const AbilityEffect *e){
    return h_restriction(g,actor,e);
}

/* ─────────────────────── h_choose_required_hearts ───────────────────────────── */
static int h_choose_required_hearts(GameState *g, int actor, const AbilityEffect *e){
    if(g->queue.resume_active) return 1;
    int cnt = e->count>=1 ? e->count : 1;
    rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,cnt,
                   e->is_optional?1:0,"choose_required_hearts");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.resume_mode = 0;
    g->queue.resume_host = s_activating_card;
    g->queue.resume_actor = actor;
    return 1;
}

/* ─────────────────────── h_choose_target_player ───────────────────────────────
   Rust engine/src/ability/effects/selection.rs:211-234:
       pub(crate) fn execute_choose_target_player(&mut self, gs, effect) {
           self.owner.executing = Some(effect.clone());
           let options = effect.choice_options_any().cloned()
               .unwrap_or_else(|| vec!["自分".to_string(), "相手".to_string()]);
           self.awaiting.choice = Some(Choice::SelectTarget {
               target: "self_or_opponent".to_string(),
               description: "Choose self or opponent".to_string(),
               description_en: Some("Choose self or opponent".to_string()),
               description_ja: Some("自分または相手を選択".to_string()),
               allow_skip: false,
               options: Some(options.to_vec()),
           });
           if crate::core::runtime_flags::logging_enabled() {
               let pp = self.player_prefix(gs);
               gs.push_rule_log_fmt(format_args!("{}: ターゲットプレイヤー選択", pp));
           }
           Ok(())
       }

   `allow_skip: false` is a LITERAL, not `effect.optional`. The C passed
   `e->is_optional ? 1 : 0`, so the 2 corpus choose_target_player effects that
   carry `optional` offered a SKIP the prompt never has: answering it with a skip
   leaves the continuation's chosen seat unset. Fixed here.

   The two checklist claims that this function does NOT move, with the Rust that
   settles both:
     - "hardcodes count=1". Rust's `Choice::SelectTarget` carries no count at
       all; `rb_emit_choice`'s `count` argument is meaningless for
       RB_CHOICE_SELECT_TARGET, so 1 is as faithful as any value.
     - "never walks e->child". Rust does not walk children here either. The
       effect is STRUCTURAL (executor.c:37-52): `effects/mod.rs` routes it
       through `normalized_sequential_steps` only for Sequential /
       LookAndSelect, so for ChooseTargetPlayer the ROOT is dispatched first and
       its steps run ONCE afterwards via the continuation the choice parks.
       Walking e->child here would run the six corpus instances' steps twice.
       FIXED (2026-12-16): the handler now parks the clone as resume_eff and
       the self_or_opponent answer arm executes the parked steps (choice.c);
       tests/test_parity_choose_target_player.c pins both seats.

   NOT LANDED, because it needs a field this test does not own: Rust publishes
   `options: effect.choice_options_any()`, carried by 10 of the corpus's
   choose_target_player nodes. RbChoice (include/rabuka.h:952-979) has no options
   array. See the checklist report for the exact BLOCKED-ON declaration. */
static int h_choose_target_player(GameState *g, int actor, const AbilityEffect *e){
    if(g->queue.resume_active) return 1;
    /* selection.rs:211 `self.owner.executing = Some(effect.clone())` -- the
       parked clone is what resume_pending_actions runs the effect_steps
       from, with the chosen target propagated by rb_set_chosen_target.
       Without it the steps (PL!N-bp3-010-P's discard->deck_bottom move)
       were unreachable: resume found no continuation effect. */
    g->queue.deferred = rb_effect_deep_clone(e);
    g->queue.resume_eff = g->queue.deferred;
    rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,
                   0,"self_or_opponent");   /* selection.rs:226 `allow_skip: false` */
    rb_choice_set_bilingual_descriptions(&g->queue.pending,
        "Choose self or opponent",
        "\xE8\x87\xAA\xE5\x88\x86\xE3\x81\x88\xE3\x81\x9F\xE3\x81\xAF\xE6\x89\x8B\xE3\x82\x92\xE9\x81\xB8\xE6\x8A\x9E");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    g->queue.resume_mode = 0;
    g->queue.resume_host = s_activating_card;
    g->queue.resume_actor = actor;
    return 1;
}

/* ── DELETED: h_custom ────────────────────────────────────────────────────────
   A THIRD copy of Rust's `AbilityResolver::execute_custom`
   (engine/src/ability/effects/dispatch.rs:238-287), and the copy that used to
   run. It is deleted because it is now UNREACHABLE, which was established by
   walking all three of this table's callers:

     1. src/ability/effects/executor.c:379-409 -- the `custom` dispatch arm calls
        rb_execute_custom_effect DIRECTLY (custom.c) and no longer falls through
        to execute_misc.
     2. src/ability/effects/misc.c both_dispatch_arm (:1848-1869) routes to this
        table only when `!rb_executor_has_executor(arm->action)`, and `custom` IS
        in that table (executor.c:33 `{"custom", 0}`), so a `target: "both"`
        custom effect goes to the executor, not here.
     3. src/turn/triggers.c:1207-1208 calls rb_execute_misc_effect under
        `!strcmp(e->action, "restriction")` only.

   The copy that survives is custom.c's rb_execute_custom_effect, and it is
   strictly more faithful than what stood here:

     - it DEEP-CLONES the effect before rewriting action/source/destination,
       which is `let mut routed = effect.clone()` (dispatch.rs:240). This copy
       hand-built a near-empty struct, so `count` was 0 and the routed
       move_cards moved nothing.
     - it holds the clone in a PINNED keep-alive pool for the duration of the
       call. This copy handed rb_effect_move_cards the address of a STACK struct,
       and the mover parks that pointer in `queue.resume_eff` (move.c:687), so
       every deck-reordering custom effect left a dangling pointer that choice.c
       read back after this frame was gone. That is the use-after-free F1 was
       opened for, and it is why the promotion had to fix the lifetime BEFORE
       flipping the dispatcher.

   Rust's own reachability, for the record: `ActionType::Custom` decodes to the
   literal "custom" (enums.rs:469) and 0 of the 2116 card-ability pairs decode
   to that action, so neither copy runs on the corpus today. The deletion is
   about removing the reachable-but-wrong twin, not about corpus behaviour. */

/* ─────────────────────── h_play_baton_touch ───────────────────────────────────
   Rule 9.6.2.3.3: baton touch replaces the member in the specified area and
   reduces the cost by that member's cost; 9.6.2.3.3.1: the play then raises the
   'baton touch' event. The double form below still obeys 9.6.2.1.2.1. */
static int h_play_baton_touch(GameState *g, int actor, const AbilityEffect *e){
    int count = e->count>=1 ? e->count : 1;
    int who = actor;
    if(e->target && (!strcmp(e->target,"opponent")||!strcmp(e->target,"p2"))) who=actor^1;

    int bt_count = (who==0) ? g->baton_touch_count_p1 : g->baton_touch_count_p2;
    if(bt_count > 0) return 1;

    if(count > 1){
        /* Double baton: choose 2 occupied stage areas, excluding members deployed
           this turn (Rule 9.6.2.1.2.1). */
        RbPlayer *P=&g->p[who];
        int no=0;
        for(int i=0;i<RB_STAGE_SIZE;i++)
            if(P->stage[i]!=RB_EMPTY_SLOT && !g->stage_arrived[who][i]) no++;
        if(no<2) return 1;
        int pairs = no*(no-1)/2;
        rb_emit_choice(g,who,RB_CHOICE_SELECT_TARGET,NULL,NULL,pairs,1,"double_baton_touch");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        g->queue.resume_mode = 1;
        g->queue.resume_eff  = (AbilityEffect *)e;
        g->queue.resume_actor = who;
        g->queue.resume_host  = -1;
        return 1;
    }
    /* Single baton: record "baton_touch_allowed:<count>" */
    {
        char b[RB_PROHIBITION_WIDTH]; int bi=0;
        const char *s="baton_touch_allowed:";
        for(const char *p=s;*p && bi<46;) b[bi++]=*p++;
        if(count>=10) b[bi++]=(char)('0'+(count/10));
        b[bi++]=(char)('0'+(count%10));
        b[bi]=0;
        rb_prohibition_add(g, b);
    }
    return 1;
}

/* ─────────────────────── h_place_energy_under_member ────────────────────────── */
/* Shared energy_deck -> under_member placement (Rust energy.rs:406-478):
   eligible = stage members matching group_names; if more than one, ask WHICH
   member (SelectCard) and park the effect with
   StageSelectIntent::PlaceEnergyDeckUnder (:442-466), answered in choice.c;
   otherwise place `count` cards from the TOP of the energy deck under the
   single eligible member (:467-477, Bag::draw is index 0).

   Rule 5.10.1: an energy card placed under a member moves into that member's
   area and is stacked under it (4.5.5); Rule 4.9.3: several cards leave the
   energy deck one at a time, as the loop below does. */
static int place_energy_deck_under_member(GameState *g, int who,
                                         const AbilityEffect *e, int count)
{
    RbPlayer *P = &g->p[who];
    /* Resolve the count through the shared dynamic-count reader: the effect
       carries its dynamic fields as extras (type/count_type/reference/...),
       NOT a literal "dynamic_count" key, so the old `if(eff_extra(e,
       "dynamic_count"))` gate never fired and 「under_count + 1」 placed 1.
       rb_effect_count is Rust's dynamic_count_any-or-count fallback
       (dynamic_count.rs resolve_dynamic_count). */
    count = rb_effect_count(g, who, s_activating_card, e, 0);
    const char *grp = eff_extra(e, "group_names");
    int eligible[RB_STAGE_SIZE]; int ne = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (P->stage[i] != RB_EMPTY_SLOT) {
            if (grp && !rb_card_matches_group_str(P->stage[i], grp)) continue;
            eligible[ne++] = i;
        }
    if (ne == 0) return 1;
    if (ne > 1) {
        rb_emit_choice(g, who, RB_CHOICE_SELECT_CARD, "stage", "member_card",
                       1, 0, NULL);
        if (grp && *grp)
            strncpy(g->queue.pending.filter_group, grp,
                    sizeof(g->queue.pending.filter_group) - 1);
        snprintf(g->queue.pending.target_player_id,
                 sizeof(g->queue.pending.target_player_id), "%s",
                 e->target ? e->target : "self");
        rb_choice_set_description(&g->queue.pending,
                                  "Select a member to place energy underneath");
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        g->queue.resume_eff = (AbilityEffect *)e;
        rb_cost_set_stage_select_intent(2);
        return 1;
    }
    int idx = eligible[0];
    for (int i = 0; i < count; i++) {
        if (P->energy_deck.n == 0) break;
        int cid = P->energy_deck.cards[0];
        for (int j = 0; j < P->energy_deck.n - 1; j++)
            P->energy_deck.cards[j] = P->energy_deck.cards[j + 1];
        P->energy_deck.n--;
        rb_stage_place_under_card(P, idx, cid);
    }
    rb_recalc_constants(g);
    return 1;
}

static int h_place_energy_under_member(GameState *g, int actor, const AbilityEffect *e){
    if (getenv("RB_STATE_DEBUG"))
        fprintf(stderr, "[PLACE_UNDER] h_place src='%s' dst='%s' target='%s' count=%d\n",
                e->source ? e->source : "-", e->destination ? e->destination : "-",
                e->target ? e->target : "-", e->count);
    int count = e->count>0 ? e->count : 1;
    /* rb_effect_count is the shared dynamic-count reader (Rust
       dynamic_count_any().map(resolve).unwrap_or(count)): the dynamic fields
       live as extras without a literal "dynamic_count" key, so the old
       `if(dyn)` gate silently skipped the resolution. */
    count = rb_effect_count(g, actor, s_activating_card, e, 0);
    if (count < 0) count = 1;
    int any_number = extra_true(e,"any_number");
    const char *source = e->source;
    const char *dest   = e->destination;
    int who = actor;
    if(e->target && !strcmp(e->target,"opponent")) who = actor^1;
    RbPlayer *P=&g->p[who];

    /* wants_wait_energy_to_zone: source under_member + destination energy.
       ZoneId equivalence: "energy" and "energy_zone" are the same zone
       (energy.rs:340-344 uses `z.equivalent(&ZoneId::Energy)`). */
    int dest_is_energy = dest && (!strcmp(dest,"energy") || !strcmp(dest,"energy_zone"));
    int wants_wait_to_zone = source && !strcmp(source,"under_member")
                           && dest_is_energy;
    int canonical_to_zone = source && !strcmp(source,"energy_deck")
                          && dest_is_energy
                          && eff_extra(e,"state_change")
                          && !strcmp(eff_extra(e,"state_change"),"wait");
    if(wants_wait_to_zone || canonical_to_zone){
        for(int i=0;i<count;i++){
            if(P->energy_deck.n==0) break;
            /* Bag::draw is index 0 (core/zones.rs:1196-1206). */
            int cid=P->energy_deck.cards[0];
            for(int j=0;j<P->energy_deck.n-1;j++)
                P->energy_deck.cards[j]=P->energy_deck.cards[j+1];
            P->energy_deck.n--;
            /* Rule 5.2.1: a wait instruction sets the card's orientation; the
               active cards are the pile's prefix, so appending past it is the
               wait state (4.7.3). */
            if(P->energy.n<RB_MAX_ZONE) P->energy.cards[P->energy.n++]=cid;
        }
        return 1;
    }
    /* under_member → empty_area */
    if(source && !strcmp(source,"under_member") && dest && !strcmp(dest,"empty_area")){
        int has_empty=0;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==RB_EMPTY_SLOT) has_empty=1;
        if(!has_empty) return 1;
        int need = count>0 ? count : 1;
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"under_member",
                       e->card_type_field[0] ? e->card_type_field : NULL,need,
                       e->is_optional?1:0,"under_member");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        return 1;
    }
    /* energy_deck → under_member */
    if(source && !strcmp(source,"energy_deck")){
        if(e->is_optional || extra_true(e,"optional")){
            rb_emit_choice(g,who,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,1,"pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
            /* Stamp the route on the ENTRY too (Rust's pause_for_choice stores
               choice.route on entry.choice_card_no, queue.rs:303-404; the C's
               emit_pay_skip_gate does the same at cost.c:698-703). Without it
               the accept arm's cost_entry_route_is_optional() test is false and
               an accepted optional placement executed NOTHING. */
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].choice_card_no = RB_ROUTE_OPTIONAL_COST;
            return 1;
        }
        return place_energy_deck_under_member(g, who, e, count);
    }
    /* under_member (general) */
    if(source && !strcmp(source,"under_member")){
        int need = any_number ? 0 : count;
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"under_member",
                       e->card_type_field[0] ? e->card_type_field : NULL,need,
                       e->is_optional?1:0,"under_member");
        /* rb_emit_choice floors count to 1 (choice.c:6120), but Rust keeps 0
           for an any_number Choice -- and stage_discard.rs:126 keys the
           any-number re-prompt on ctx.count == 0. Without this the awakening
           prompt moved exactly one card and stranded the rest
           (parity_under_member awakening_move_all_energy). */
        g->queue.pending.count = need;
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        return 1;
    }
    /* energy_zone → under_member (default) */
    if(P->energy.n==0) return 1;
    {
        /* energy.rs:520-565 -- Rust raises this SelectCard whenever the energy
           zone is non-empty; it does NOT require a member in a particular
           area first. The area is resolved when the ANSWER is applied
           (place_energy_under_member_selected, handlers.rs:1360-1431: the
           activating card's slot, else the moved card's slot, else
           centre/left/right), and an energy that finds no host returns to the
           energy deck (Rule 10.5.4). The C pre-check on stage[area] (area was
           always Centre when the effect names no destination) suppressed the
           prompt whenever the member had just debuted into the VACATED area
           -- parity_cce_gaps i1/i2/i4. */
        rb_emit_choice(g,who,RB_CHOICE_SELECT_CARD,"energy","energy_card",
                       count,e->is_optional?1:0,"under_member");
        /* Carry multiple_targets to the answer: the distribution rule
           (handlers.rs:1368-1385) reads the effect, which the resolver has
           already released by then. */
        g->queue.pending.multiple_targets = extra_true(e, "multiple_targets") ? 1 : 0;
        if (g->queue.pending.multiple_targets) {
            /* handlers.rs:1468-1497: this member first, then one other stage
               member matching the printed group. Resolved HERE because the
               effect and host are both still in scope; the answer path only
               carries the plan. */
            int this_idx = -1;
            int act = s_activating_card >= 0 ? s_activating_card : g->activating_card;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] == act) { this_idx = i; break; }
            int other = -1;
            const char *grp = eff_extra(e, "group_names");
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                if (i == this_idx || P->stage[i] == RB_EMPTY_SLOT) continue;
                if (!grp || !*grp || rb_card_matches_group_str(P->stage[i], grp)) {
                    other = i; break;
                }
            }
            g->queue.pending.under_hosts[0] = this_idx;
            g->queue.pending.under_hosts[1] = other;
            g->queue.pending.n_under_hosts = 2;
        }
    rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        /* energy.rs:535-561 (Rust): BOTH energy states are selectable here, so
           the menu spells the pile out -- the description used to be empty
           (measured A1: description=""). */
        {
            int active_n = P->energy_active;
            if (active_n > P->energy.n) active_n = P->energy.n;
            int waited_n = P->energy.n - active_n;
            char desc_en[192], desc_ja[192];
            snprintf(desc_en, sizeof desc_en,
                     "Choose %d energy card(s) to place under member (active: %d, waited: %d)",
                     count, active_n, waited_n);
            snprintf(desc_ja, sizeof desc_ja,
                     "このメンバーの下に置くエネルギーカードを%d枚選択（アクティブ：%d、ウェイト：%d）",
                     count, active_n, waited_n);
            rb_choice_set_description(&g->queue.pending, desc_en);
            strncpy(g->queue.pending.description_ja, desc_ja,
                    sizeof(g->queue.pending.description_ja) - 1);
        }
        return 1;
    }
}

/* ─────────────────────── h_execute_position_change ─────────────────────────── */
static int h_rotation(GameState *g, int actor, const AbilityEffect *e);
static int h_execute_position_change(GameState *g, int actor, const AbilityEffect *e);
/* Defined below with handle_both_targets; the target="both" arm of
   execute_position_change needs the same faithful retargeting clone. */
static void both_variant_into(const AbilityEffect *e, const char *target, AbilityEffect *out);

/* The position-destination prompt emitter for the THREE arms of
   execute_position_change that share one shape.

   Rust raises `Choice::SelectTarget { target: "position|destination", .. }` from
   FOUR places inside execute_position_change, and each stamps the entry's route
   immediately BEFORE, with the raw string naming the move:

     position.rs:151-154  "position_change:{target}:{cur_area}"
     position.rs:273-277  "position_change:{target}:select"
     position.rs:427-431  "position_change:{target}:{position}"

   Those three come through here. The fourth (position.rs:204-208, the literal
   "position_change:opponent:front") keeps its own body, because the C's choice.c
   dispatches that answer off the CHOICE's `target` field rather than off the
   entry's route — see the comment on that arm.

   The route belongs on the ENTRY: queue.rs:340-342 and abilities.rs:2154-2160
   both match `entry.choice_card_no`'s Raw string, and that string is what decides
   the prompt's seat. `has_choice_route_raw` / `choice_route_raw` carry it.

   `route_target` / `route_tail` are the two format! arguments at the matching
   Rust site. Stamping BEFORE the emit matches Rust, where the route write
   precedes the choice assignment; rb_queue_set_choice_route_raw deliberately
   no-ops when there is no current entry, which is the C equivalent of Rust's
   `current_entry_mut()` returning None at position.rs:151 / :273 / :427. */
/* Defined at :2212, below this call site; forward-declared so the entry-minting
 * below can name the ability MASTER the way misc.c:2334 does. */
static int both_master(const GameState *g, int actor);

static int position_destination_prompt(GameState *g, int actor, const AbilityEffect *e,
                                       const char *route_target, const char *route_tail)
{
    char raw[64];
    snprintf(raw, sizeof(raw), "position_change:%s:%s",
             (route_target && *route_target) ? route_target : "self",
             route_tail ? route_tail : "");
    /* THE MISSING ENTRY, and it is the same close misc.c already does at :2348.
     * `rb_queue_set_choice_route_raw` is a NO-OP when there is no current entry
     * (ability_queue.c:468-469), and Rust's `current_entry_mut()` at
     * position.rs:151 / :273 / :427 is never None because Rust reaches these
     * lines from inside execute_effect, which always runs attached to an entry
     * (queue.rs:311-409 mints a dummy for the Idle state). The C reaches the
     * same line with n_entries == 0 -- the resolver's own RESUME_CAPTURE line
     * reports `cur=0 n=0` on this path -- so the route was silently dropped,
     * the answer arrived with no `position_change` prefix at all, and
     * `explicit_source_pos` stayed NULL.
     *
     * Minting is SAFE here and only here: rb_queue_ensure_current_entry only
     * mints when `cur` is out of range, which is precisely the case where there
     * is nothing behind `cur` to orphan. live.c:1598-1603 records the measured
     * cost of minting UNCONDITIONALLY (10 lines in parity_sequential). */
    {
        int master = both_master(g, actor);
        rb_queue_ensure_current_entry(g, master == 0 ? "p1" : "p2");
    }
    rb_queue_set_choice_route_raw(g, raw);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1,
                   e->is_optional ? 1 : 0, "position|destination");
    /* The ordered candidate list Rust's SelectCard carries (filtered_indices =
       the destination stage slots; Rust's generated actions omit the member's
       own area, so exclude it when the route tail names it). The answer is an
       INDEX INTO THIS LIST -- the area_select convention in choice.c -- and the
       answer handler maps it back (choice.c, rb_resolver_handle_position_change_
       choice). Without it a caller can only use the raw slot number. */
    g->queue.pending.n_filtered_indices = 0;
    {
        int src = (route_tail && *route_tail) ? rb_stage_position_index(route_tail) : -1;
        for (int i = 0; i < RB_STAGE_SIZE && g->queue.pending.n_filtered_indices < RB_MAX_ZONE; i++) {
            if (i == src) continue;
            g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = i;
        }
    }
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
    return 1;
}

/* Declared by choice.c (the resolver-owned selection.area). */
int rb_selection_area_take(char *out, size_t outsz);
const AbilityEffect *rb_selection_area_step(void);

/* Rule 11.11: position change moves a member to another area; 11.11.2: if the
   destination already holds a member, the two exchange areas. */
static int h_execute_position_change(GameState *g, int actor, const AbilityEffect *e){
    int target_is_both = e->target && !strcmp(e->target,"both");
    const char *trigger_type  = eff_extra(e,"trigger_type");
    const char *target        = e->target ? e->target : "self";
    const char *target_member = eff_extra(e,"target_member");
    if(!target_member) target_member = "this_member";
    const char *pos_param = eff_extra(e,"position")
                         ? eff_extra(e,"position")
                         : eff_extra(e,"source_position");

    /* The stage this call acts on. Rust reads it through
       `gs.resolve_target_player(target)` at every use inside
       execute_position_change (position.rs:129, :332, :361, :417), and
       `target` is the RECURSION's parameter — on the target="both" recursion
       that is "opponent", not the master. Binding P to the raw `actor` made
       every below-the-both arm read the master's stage on the opponent pass.
       That was invisible while the both arm only ever emitted a prompt, but it
       decides the source-position arms now that the branch really recurses:
       PL!SP-bp5-010-* (target="both", source_position="center", NO
       multiple_targets) asks each side to move its own Center member, so the
       opponent pass must look at the OPPONENT's stage. Measured before this
       fix, on test_wien_opponent_center_only: the opponent's choice was never
       raised ("Q223: the opponent owns the destination choice for their center
       member" failed) because the emptiness test at position.rs:419 read P1's
       Center, which is empty. misc_target_player is the same
       resolve_target_player mapping used everywhere else in this file. */
    int tgt_player = misc_target_player(actor, e);
    RbPlayer *P=&g->p[tgt_player];
    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_position_change]]");

    /* each_time watcher — position.rs:151-154 stamps the triggering member's own
       area as the tail. The member to move is Rust's
       `ability_queue.current_entry().triggering_member_id`
       (position.rs:126-130, execute_each_time_watcher), NOT the activating
       watcher: the watcher is usually a LIVE card (Dancing stars) that is not on
       stage at all, so looking it up in the stage found nothing and the prompt
       was never raised. resume_host/activating_card stay as the fallback for
       entries that carry no triggering member (the pre-existing behaviour).
       Q255: the parsed `position` field belongs to the TRIGGER clause and is
       never read as a source or destination -- the resolver may already have
       left that area. */
    if(trigger_type && !strcmp(trigger_type,"each_time")){
        int tm = -1;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            tm = g->queue.entries[g->queue.cur].triggering_member_id;
        if (tm < 0) tm = g->queue.resume_host>=0 ? g->queue.resume_host : s_activating_card;
        int cur=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==tm){cur=i;break;}
        if(getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[POS_EACH_TIME] target=%s tm=%d cur=%d act=%d resume_host=%d\n",
                    target, tm, cur, s_activating_card, g->queue.resume_host);
        if(cur>=0)
            return position_destination_prompt(g, actor, e, target,
                                               cur==0 ? "left" : (cur==1 ? "center" : "right"));
        return 1;
    }
    /* destination already specified */
    const char *dest = e->destination;
    if(dest && *dest){
        /* position.rs:204-214. Rust raises SelectTarget{target:"position|destination"}
           and writes "position_change:opponent:front" to the ENTRY. The C instead
           carries that route string in the CHOICE's own `target`, because
           rb_resolver_handle_select_target dispatches the answer on
           `strstr(tgt, "position_change")` (choice.c:3764-3767) and never reads
           the entry's route. That field is therefore load-bearing for the resume:
           normalizing it to "position|destination" sends the answer into
           choice.c:3701-3715, which hardcodes "position_change:self" and moves the
           WRONG side's stage. Measured cost of that normalization:
           parity_trigger_paths s2_pb1_006_opponent_drag_arms_per_move regressed —
           "drag #1 moved the P1 watcher into Center (stage[1]=-1, want 2639)".

           So the literal stays and the entry gets the route as well. The entry
           route is the half Rust needs and choice.c does not read: it is what
           queue.rs:341 / abilities.rs:2159 match to route the prompt's seat.
           Collapsing the C onto the entry's route is a choice.c change, reported
           as a cross-file request rather than made here. */
        if(!strcmp(dest,"front") && !strcmp(target,"opponent")){
            /* position.rs:270-272 -- the source list is built FIRST and an
               empty one returns Ok(()) with NO choice. The front source list is
               the target stage's occupied areas, so an empty opponent stage
               must ask nothing. Rust twin:
               effects/position/area_move/himeno_debut_opponent_member_moved_to_
               own_front_area_test.rs:127-147 `himeno_front_no_opponent_skill_
               fails` asserts !has_pending_choice. The C raised the prompt
               unconditionally (same defect the `select` arm below fixes at
               :2486). */
            int any_occupied = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (g->p[tgt_player].stage[i] != RB_EMPTY_SLOT) { any_occupied = 1; break; }
            if (!any_occupied) return 1;
            rb_queue_set_choice_route_raw(g, "position_change:opponent:front");
            rb_emit_choice(g,actor,RB_CHOICE_SELECT_TARGET,NULL,NULL,1,
                           e->is_optional?1:0,"position_change:opponent:front");
            rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
            return 1;
        }
        return rb_position_change_with_destination(g,actor,e,dest,s_activating_card);
    }
    /* target_member == select — position.rs:224-288.
     *
     * Rust builds `valid_sources` FIRST and RETURNS `Ok(())` when it is empty
     * (:270-272), so a select with no eligible member raises NO choice and the
     * ability resolves to nothing. The C emitted the prompt unconditionally, so
     * every 「どちらのメンバーを」 on an empty (or fully group/exclude-filtered)
     * stage parked the queue on a question Rust never asked.
     *
     * The list itself (:225-269) is: for each area 0..2 on the target's stage
     * (BOTH seats when the effect names no explicit `target`, only `target`
     * otherwise — :231-240), skip an empty slot, skip the activating card when
     * `exclude_self` (:250-252), skip an area whose occupant matches none of
     * `group_names` (:253-259), and push `"{player_key}:{pos}"` for the
     * seat-agnostic form or the bare `pos` for the explicit one (:261-265).
     *
     * `exclude_self` compares against `gs.activating_card`
     * (position.rs:250), which is condition.rs:94's `activating_card_id` — the
     * host is NOT the right reference and is not used here at all. */
    if(target_member && !strcmp(target_member,"select")){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_2D(char, valid, 8, 24);
        if (!valid) return 0;
#else
        char valid[8][24];
#endif
        int enc[8];
        int nv = 0;
        int has_explicit_target = (e->target && *e->target);
        const char *gn_csv = eff_extra(e,"group_names");
        int excl_self = extra_true(e,"exclude_self");
        int act = g->activating_card;
        for (int side = 0; side < 2 && nv < 8; side++) {
            const char *pkey;
            int who;
            if (has_explicit_target) {
                if (side > 0) break;
                who = tgt_player; pkey = target;
            } else {
                who = (side == 0) ? misc_target_player(actor, e) : (misc_target_player(actor, e) ^ 1);
                pkey = (side == 0) ? "self" : "opponent";
            }
            const RbPlayer *SP = &g->p[who];
            for (int i = 0; i < RB_STAGE_SIZE && nv < 8; i++) {
                int card_id = SP->stage[i];
                if (card_id == RB_EMPTY_SLOT) continue;
                if (excl_self && act >= 0 && card_id == act) continue;
                if (gn_csv && *gn_csv && !misc_group_name_any(card_id, gn_csv)) continue;
                const char *pos = i == 0 ? "left" : (i == 1 ? "center" : "right");
                if (has_explicit_target) snprintf(valid[nv], sizeof valid[nv], "%s", pos);
                else                    snprintf(valid[nv], sizeof valid[nv], "%s:%s", pkey, pos);
                /* Rust's option strings carry the seat ("opponent:center",
                   position.rs:260-262) and the answer handler splits it back
                   out (choice/position.rs:61-66: modified.target = player
                   prefix, explicit_source_pos = position). The flat C choice
                   has no option strings, so the seat rides the index:
                   area + RB_STAGE_SIZE*seat, the convention
                   rb_resolver_handle_position_change_choice already decodes
                   (choice.c: "sel_seat = sel_area >= RB_STAGE_SIZE"). Without
                   it the seat was lost and the swap ran on the resolver's own
                   stage. */
                enc[nv] = has_explicit_target ? i
                        : i + ((pkey && !strcmp(pkey, "opponent")) ? RB_STAGE_SIZE : 0);
                nv++;
            }
        }
        if (nv == 0) return 1;      /* position.rs:270-272 */
        /* The member prompt's route carries the FIXED destination on its tail
           ("select:{dest}") because the answer-time entry is a placeholder
           with no effect to read: Rust's fixed-destination arm reads
           modified.position_any() (choice/position.rs:93-96), which the C
           handler cannot do. Only `position` is that fixed destination --
           source_position is a SOURCE for Rust even on a select answer. */
        const char *fixed = eff_extra(e, "position");
        char tail[32];
        if (fixed && *fixed) snprintf(tail, sizeof tail, "select:%s", fixed);
        else                 snprintf(tail, sizeof tail, "select");
        int r = position_destination_prompt(g, actor, e, target, tail);
        /* The generic emitter fills the list with every area except the route
           tail; the Rust list is exactly valid_sources (position.rs:222-266),
           so replace it (and the count) with the encoded one. */
        g->queue.pending.n_filtered_indices = 0;
        for (int v = 0; v < nv; v++)
            g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = enc[v];
        g->queue.pending.count = nv;
        return r;
    }
    /* both target — position.rs:291-317. Rust RECURSES with a cloned effect whose
       target is "opponent", and only recurses again for "self" if that first
       pass left no awaiting choice. Recursing is what makes the arms below
       reachable at all on that pass: the clone's target is a real player, so
       `target_is_both` is false and `target_member` defaults to "this_member".

       The previous C arm collapsed the whole branch into ONE
       position_destination_prompt for the opponent with tail "select". That is
       unreachable as a rotation: it neither recursed nor consulted
       multiple_targets, so EVERY target="both" position_change stopped at a
       prompt. Measured on PL!SP-pb1-003-R (cards/abilities.json ab#0:
       target="both", multiple_targets=true, position="left_side", NO
       `destination` field at all): stage[0] stayed syncrie_a instead of
       syncrie_b, stage[1] held chisato instead of chisato-in-center-per-map,
       and the test's "asks nothing" assertion failed because the prompt WAS
       raised. Rust position.rs:319-326 takes the rotation arm on the recursion
       and rotates both stages with no choice.

       Order note: this arm stays BELOW the destination arm because Rust checks
       destination FIRST (position.rs:190) and reaches the rotation check only
       afterwards (:319). The two conditions cannot both be true for any corpus
       ability — the only target="both" position_change effects are chisato
       (multiple_targets + position, no destination) and PL!SP-bp5-010-*
       (source_position only, no multiple_targets) — so the relative order is
       not observable, and matching Rust's order is the safe choice. */
    if(target_is_both){
        int had_choice_before = g->queue.has_pending;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, for_opponent);
        if (!for_opponent) return 1;
#else
        AbilityEffect for_opponent_buf;
        AbilityEffect *for_opponent = &for_opponent_buf;
#endif
        both_variant_into(e, "opponent", for_opponent);
        h_execute_position_change(g, actor, for_opponent);
        /* position.rs:301-315: the self arm runs immediately when the opponent
           pass raised nothing, and is otherwise PARKED as a pending action to
           run after that answer arrives. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, for_self);
        if (!for_self) return 1;
#else
        AbilityEffect for_self_buf;
        AbilityEffect *for_self = &for_self_buf;
#endif
        both_variant_into(e, "self", for_self);
        if(g->queue.has_pending && !had_choice_before){
            AbilityEffect *actions[RB_ENTRY_PENDING_CAP];
            int n=0, cur=g->queue.cur;
            if(cur>=0 && cur<g->queue.n_entries){
                RbQueueEntry *en=&g->queue.entries[cur];
                for(int i=0;i<en->pending_actions_n;i++){
                    AbilityEffect *p=en->pending_actions[i];
                    en->pending_actions[i]=NULL;
                    if(!p) continue;
                    if(n<RB_ENTRY_PENDING_CAP) actions[n++]=p;
                    else rb_effect_free(p);
                }
                en->pending_actions_n=0;
            }
            if(n<RB_ENTRY_PENDING_CAP) actions[n++]=rb_effect_deep_clone(for_self);
            rb_queue_store_pending_actions(g, actions, n);
            for(int i=0;i<n;i++) rb_effect_free(actions[i]);
            return 1;
        }
        h_execute_position_change(g, actor, for_self);
        return 1;
    }
    /* multiple_targets + position → rotation */
    if(extra_true(e,"multiple_targets") && pos_param)
        return h_rotation(g,actor,e);
    /* multiple_targets formation (this_member multiple) — position.rs:328-410.
     *
     * Rust collects every occupied stage slot into `card_ids` and RETURNS
     * `Ok(())` when it is empty (:339-341). It then seeds
     * `formation_plan` with ALL of those members and an EMPTY destination
     * (:346) — which is what drives the zone exclusion in
     * compute_valid_position_destinations (:702-707) for every LATER member —
     * computes the first member's valid destinations, and returns `Ok(())`
     * with the plan CLEARED if that list is empty (:371-374).
     *
     * The C raised the prompt with no emptiness check and no plan at all, so a
     * formation change on a one-member or fully-excluded stage parked the queue
     * on a question Rust never asked. Both guards are reproduced; the plan is
     * computed locally and passed to rb_misc_position_destinations as the
     * claimed-zone set, which is the only consumer the destination list has. */
    if(extra_true(e,"multiple_targets") && !strcmp(target_member,"this_member")){
        int first_idx = -1;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) { first_idx = i; break; }
        if (first_idx < 0) return 1;              /* position.rs:339-341 */
        RbFormationSlot plan[RB_STAGE_SIZE];
        int np = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] != RB_EMPTY_SLOT) {
                plan[np].member_id = P->stage[i];
                plan[np].dest_area  = -1;          /* position.rs:346 — unassigned */
                np++;
            }
        int areas[RB_STAGE_SIZE];
        int na = rb_misc_position_destinations(g, tgt_player, e, s_activating_card,
                                               plan, np, areas, RB_STAGE_SIZE);
        if (na == 0)
            return 1;                              /* position.rs:371-374 */
        /* The route names the FIRST plan member by card id, which is what the
           answer handler parses back to a plan slot: Rust writes
           "position_change:self:{first_card_id}" at position.rs:378-383 and
           every later prompt repeats it for the next member
           (choice/position.rs:214-219). A literal "this_member" tail never
           resolved (rb_stage_position_index returns -1 for it), so the answer
           fell through to the single-member swap and the plan was never fed. */
        char tail[24];
        snprintf(tail, sizeof tail, "%d", plan[0].member_id);
        int r = position_destination_prompt(g, actor, e, target, tail);
        /* The default emitter drops the source area; Rust's formation list is
           exactly compute_valid_position_destinations (position.rs:372-373),
           which KEEPS it when multiple_targets is set (:779-787). Replace the
           list and the count with the computed one. */
        g->queue.pending.n_filtered_indices = 0;
        for (int v = 0; v < na; v++)
            g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = areas[v];
        g->queue.pending.count = na;
        return r;
    }
    /* source-position branch — position.rs:427-431 */
    if(pos_param && *pos_param){
        int src=rb_stage_position_index(pos_param);
        if(src>=0 && P->stage[src]!=RB_EMPTY_SLOT){
            /* position.rs:422-426 — compute_valid_position_destinations runs and
               an EMPTY list returns `Ok(())`: no choice is raised and the ability
               resolves to nothing. The C raised the prompt regardless, parking the
               queue on a question with no legal answer. */
            int areas[RB_STAGE_SIZE];
            if (rb_misc_position_destinations(g, tgt_player, e, s_activating_card,
                                              NULL, 0, areas, RB_STAGE_SIZE) == 0)
                return 1;
            return position_destination_prompt(g, actor, e, target, pos_param);
        }
        return 1;
    }
    /* generic this_member move of activating card */
    {
        /* position.rs:445-452: a stored area_select answer is the DESTINATION
           of the next destination-less position_change, consumed exactly once
           (`selection.area.take()`). The C applies the swap at the answer site
           (the only frame that survives the prompt) and re-arms the area for
           THIS step (rb_selection_area_step); consuming it here just retires
           the stale answer so the step does not move the member a second time. */
        char stored_area[16];
        /* pending_actions holds deep clones, so s_selection_area_step is an
           arming flag (non-NULL) consumed by this next destination-less
           position_change rather than matched by AST node pointer identity. */
        if (rb_selection_area_step() != NULL &&
            rb_selection_area_take(stored_area, sizeof stored_area))
            return 1;
        /* position.rs:468-471 — same empty-list early return, ahead of the
           activating card's position lookup. */
        int areas[RB_STAGE_SIZE];
        if (rb_misc_position_destinations(g, tgt_player, e, s_activating_card,
                                          NULL, 0, areas, RB_STAGE_SIZE) == 0)
            return 1;
        int from=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i]==s_activating_card){from=i;break;}
        return position_destination_prompt(g, actor, e, target,
                from>=0 ? (from==0 ? "left" : (from==1 ? "center" : "right"))
                        : "this_member");
    }
}

/* ─────────────────────── h_rotation ─────────────────────────────────────────── */
static int h_rotation(GameState *g, int actor, const AbilityEffect *e){
    /* Rust execute_rotation, engine/src/ability/effects/position.rs:1124-1202
       (the "misc.rs:3570" citation that used to sit here was stale — the function
       moved to position.rs and now sits at :1124). Reached from Rust at
       position.rs:325, INSIDE `if target_member == "this_member"`, and
       dispatched as ActionType::Rotation at effects/dispatch.rs:91.

       Rust takes a LIST of targets — `vec!["self", "opponent"]` for "both",
       otherwise the single target (position.rs:1130-1134) — and loops it at
       :1136. The C never reaches that loop shape for "both": the target="both"
       arm above RECURSES instead, once per player, so `e->target` is always one
       real player by the time control gets here. That is behaviourally
       equivalent (each pass rotates exactly one stage, same map, same
       bookkeeping) and it is what makes the recursion reachable at all — but it
       is why `t` below can never be "both".
       Rule 11.12.1: moving every stage member to another area is a formation
       change, and 11.12.2 is why the permutation below keeps one member per
       area (the per-area flags must travel with their cards for the same
       reason). */
    int tgt = misc_target_player(actor, e);
    RbPlayer *P=&g->p[tgt];

    /* Snapshot current stage */
    int snap_cards[RB_STAGE_SIZE];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbBag, snap_under, RB_STAGE_SIZE);
    if (!snap_under) return 0;
#else
    RbBag snap_under[RB_STAGE_SIZE];
#endif
    int snap_wait[RB_STAGE_SIZE];
    int snap_arrived[RB_STAGE_SIZE];
    for(int i=0;i<RB_STAGE_SIZE;i++){
        snap_cards[i]=P->stage[i];
        snap_under[i]=P->under_cards[i];
        snap_wait[i]=P->stage_wait[i];
        /* Rust's deployed_this_turn is per CARD (core/player.rs:200), so it has to
           rotate with the cards. The C stores it per AREA (rabuka.h:1747), which
           is only equivalent while each card stays put — see stage_swap's comment
           for the Rule 11.10 divergence this prevents. Without the snapshot the
           rotation CLEARED every flag, unlocking all three areas and letting a
           member deployed this turn be baton-touched. */
        snap_arrived[i]=g->stage_arrived[tgt][i];
    }

    /* Rotation: left(0)→right(2), center(1)→left(0), right(2)→center(1) */
    const int rot_map[3]={2,0,1};
    for(int i=0;i<RB_STAGE_SIZE;i++){
        P->stage[i]=RB_EMPTY_SLOT;
        P->under_cards[i].n=0;
        P->stage_wait[i]=0;
        g->stage_arrived[tgt][i]=0;
    }
    for(int src=0;src<RB_STAGE_SIZE;src++){
        int cid=snap_cards[src];
        if(cid==RB_EMPTY_SLOT) continue;
        int dst=rot_map[src];
        P->stage[dst]=cid;
        P->under_cards[dst]=snap_under[src];
        P->stage_wait[dst]=snap_wait[src];
        g->stage_arrived[tgt][dst]=snap_arrived[src];
        record_movement(g,cid);
    }
    g->position_change_occurred_this_turn=1;
    g->formation_change_occurred_this_turn=1;
    rb_recalc_constants(g);
    if(s_activating_card>=0)
        rule_log_activated(g,s_activating_card,"[[log_rotation]]");
    return 1;
}

/* ─────────────────────── h_choice (execute_choice) ──────────────────────────────
   Rust misc.rs:3724-3777 execute_choice. Its choice_card_no / conditional_choice
   / choice_player_id writes live at choice.rs:130-154, INSIDE
   store_pending_choice — which the C reaches as rb_queue_pause_for_choice.
   choice.rs:142-153 is the seat rule, and it must be reproduced HERE because
   pause_for_choice has no `choice_maker` and cannot derive it:

       if choice_maker == Some("opponent") {
           let opponent_id = if entry.player_id == "p1" { "p2" } else { "p1" };
           entry.choice_player_id = Some(opponent_id);
       } else {
           entry.choice_player_id = Some(entry.player_id.clone());
       }

   Two details are load-bearing:

   - It measures against the ENTRY's player_id (the ability MASTER), not
     g->active and not against the computed `who`. On a `target="both"` split the
     entry's player_id is still the master while `who` has already been resolved,
     so the two disagree and using `who` stamps the wrong seat.

   - The write is UNCONDITIONAL, so it cannot be left to pause_for_choice's
     `choice_player_id.is_empty()` default: that default runs only when nothing
     stamped the seat, and here something always does. Stamping before the pause
     also matches Rust, where store_pending_choice sets the field and THEN calls
     pause_for_choice, whose queue.rs:329 `is_some()` guard sees it and skips the
     universal default.
    Rule 9.6.2.2: a card or ability that requires a choice has it made while the
    card is played / the ability resolves -- this handler owns that prompt. */
static int h_choice(GameState *g, int actor, const AbilityEffect *e){
    /* If already resolving (resume path), skip re-emit */
    if(g->queue.resume_active) return 1;

    /* Rust's execute_effect always runs attached to a queue entry
       (queue.rs:311-409), so pause_for_choice always has one to stamp. The C
       can reach h_choice with n_entries == 0 (measured d: Emma's debut played
       from hand), leaving choice_player_id unstamped and the choice hosted by
       no entry. Mint only when nothing is pending (a pending answer belongs to
       the existing entry and cur must not move). */
    if(!g->queue.has_pending &&
       (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries))
        rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");

    const char *choice_maker = eff_extra(e,"choice_maker");
    /* The choice maker is relative to the ABILITY's owner (the entry's
       player_id), not to the active seat: Emma's debut is played by p1 on a p1
       turn and still asks the OPPONENT of p1. */
    int base_seat = g->active;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[g->queue.cur].player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            base_seat = pid[1] - '1';
    }
    int who = base_seat;
    if(choice_maker && !strcmp(choice_maker,"opponent")) who = base_seat^1;

    if(g->queue.has_pending) return 1;

    int cnt   = e->count>=0 ? e->count : 1;
    int allow = e->is_optional ? 1 : 0;
    for (int i = 0; i < g->queue.choice_options_n; i++) {
        rb_effect_free(g->queue.choice_options[i]);
        g->queue.choice_options[i] = NULL;
    }
    g->queue.choice_options_n = 0;
    g->queue.choice_reprompt_pending = 0;
    /* Options are stored in PRINTED order, exactly as Rust does:
       misc.rs:3738-3743 builds `ConditionalChoice::Effects(opts.to_vec())`
       from the decoded `options` slice in wire order, and choice.rs:2606-2612
       resolves the answer with `all_options[idx]` — the SAME index the player
       picked. This used to walk the array backwards
       (`source_index = n_options - 1 - i`), so option 0 reached the player as
       the LAST printed option and every multi-option `choice` ability resolved
       the wrong branch. */
    for (int i = 0; i < e->n_options && i < RB_ENTRY_PENDING_CAP; i++) {
        g->queue.choice_options[i] = rb_effect_deep_clone(e->options[i]);
        if (g->queue.choice_options[i]) g->queue.choice_options_n++;
    }

    /* Propagate parent choice's group_names to each child option (unless options
       define their own groups). */
    const char *group_names = eff_extra(e,"group_names");
    const char *alternative_count_type = eff_extra(e,"alternative_count_type");
    /* choice.rs:102-144 -- the parent's group_names is a SELECTION filter only
       when it is not a condition threshold (no alternative_count_type, no
       alternative_condition), no option carries its own groups, and the text
       is not the につき per-card shape. Kanon PL!SP-pb2-001-R's followup
       hand->stage move lost 『Liella!』 without this and prompted over every
       member in hand instead of taking the revealed one. */
    int options_have_own_groups = 0;
    for (int i = 0; i < e->n_options; i++)
        if (e->options[i] && eff_extra(e->options[i], "group_names"))
            { options_have_own_groups = 1; break; }
    int propagate_group = group_names && *group_names &&
        !alternative_count_type && !e->alternative_condition &&
        !options_have_own_groups &&
        !(e->text && strstr(e->text, "\xE3\x81\xAB\xE3\x81\xA4\xE3\x81\x8D" /* につき */));
    if (propagate_group) {
        for (int i = 0; i < g->queue.choice_options_n; i++) {
            AbilityEffect *opt = g->queue.choice_options[i];
            if (!opt || eff_extra(opt, "group_names")) continue;
            if (opt->n_extra >= RB_MAX_EXTRA) continue;
            opt->extra_k[opt->n_extra] = rb_strdup2("group_names");
            opt->extra_v[opt->n_extra] = rb_strdup2(group_names);
            opt->n_extra++;
        }
    }
    g->queue.choice_reprompt_pending = e->alternative_condition &&
        alternative_count_type && !strcmp(alternative_count_type,"any_number") &&
        rb_eval_condition_for_host(g, actor, g->queue.resume_host, e->alternative_condition);
    char choice_debug[128];
    snprintf(choice_debug, sizeof(choice_debug),
             "[CHOICE_C] options=%d any_number=%d pending_options=%d",
             e->n_options, g->queue.choice_reprompt_pending, g->queue.choice_options_n);
    rb_log_push_verdict(choice_debug, "debug", 1);
    fprintf(stderr, "%s\n", choice_debug);

    rb_emit_choice(g, who, RB_CHOICE_SELECT_TARGET, NULL, NULL, cnt, allow, "choice");
    if(group_names && *group_names)
        strncpy(g->queue.pending.filter_group, group_names,
                sizeof(g->queue.pending.filter_group)-1);
    /* choice.rs:143-153 — the seat, written BEFORE the pause so it is the
       `is_some()` value queue.rs:329 tests and the universal default skips it.
       Measured from the entry's player_id (the ability master), per
       choice.rs:144-149. A prompt with no current entry has no master to measure
       from and, exactly like Rust's current_entry_mut() returning None, stays
       unstamped. */
    {
        int cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            RbQueueEntry *ent = &g->queue.entries[cur];
            const char *master = ent->player_id[0] ? ent->player_id
                                                   : (actor == 0 ? "p1" : "p2");
            const char *seat = (choice_maker && !strcmp(choice_maker, "opponent"))
                             ? ((master[0] == 'p' && master[1] == '1') ? "p2" : "p1")
                             : master;
            snprintf(ent->choice_player_id, sizeof(ent->choice_player_id), "%s", seat);
        }
    }
    rb_queue_pause_for_choice(g, &g->queue.pending);
    /* choice.rs:231-239 — 「『X』のカード1枚につき、以下から1つを選ぶ」
       (PL!-pb2-016-P＋/R) stores the number of FURTHER offerings on the queue
       entry before the first prompt resolves, so the per-card choice repeats
       once per qualifying card (「同じ選択肢を2回以上選んでもよい」). */
    {
        extern int rb_rules_per_card_choice_repeats(GameState *g, int actor, const AbilityEffect *e);
        extern void rb_rules_set_choice_repeats(GameState *g, int n);
        rb_rules_set_choice_repeats(g, rb_rules_per_card_choice_repeats(g, actor, e));
    }
    g->queue.actor = who;
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_CONDITIONAL_CHOICE);
    g->queue.resume_mode  = 0;
    g->queue.resume_actor = who;
    return 1;
}

/* ─────────────────────── rb_effect_pay_cost_all_discard ─────────────────────── */
int rb_effect_pay_cost_all_discard(GameState *g, int actor, const AbilityEffect *e){
    if(!g) return 0;
    /* Rule 9.4.2: paying a cost performs the actions the cost names; each card
       leaving the hand is the 置く move of Rule 5.4.1 into the waitroom
       (4.12.1). */
    int who = actor;
    /* A MISSING cost is "self", never a crash.
     *
     * Rust, cost/handlers.rs:1683-1695 (`handle_pay_cost_all_discard`, the tree
     * I read on 2026-10-04):
     *
     *     let cost = gs.ability_queue.current_entry().and_then(|e| e.ability.cost.clone());
     *     let target_str = cost.as_ref().and_then(|c| c.target.as_deref()).unwrap_or("self");
     *     let source     = cost.as_ref().and_then(|c| c.source_str()).unwrap_or("hand");
     *     let player = gs.resolve_target_player_mut(target_str);
     *
     * `unwrap_or("self")` is the whole rule: a cost that is absent (no queue
     * entry, or an entry with no cost) still discards the ACTOR's hand. The C
     * had `if(e->target && ...)` with no `e` guard at all, and its only caller
     * that can pass NULL is rb_handle_pay_cost_all_discard (cost.c:2371-2374),
     * which forwards `rb_entry_cost(g)`. That is NULL on the 登場 path, which
     * resolves the ability INLINE and never mints a queue entry
     * (engine.c:861-931 parks ab.effect in queue.deferred and n_entries stays
     * 0 — the engine's own trace prints `cur=0 n=0`), so `rb_entry_current_target`
     * fails and `rb_entry_cost` returns NULL. The very first statement of this
     * function therefore dereferenced NULL and took the process down with
     * SIGSEGV: tests/test_parity_look_per_card.c `n_tomari_accept_6` and
     * `n_tomari_empty_hand`, both on the newly-routed
     * `pay_cost_all:discard_all` prompt (PL!SP-bp7-011-R / -P, ability #0).
     *
     * Two prompts deep: the 登場 prompt is answered, the engine opens the
     * next one, and the answer to THAT one is what runs this arm.
     *
     * `rb_effect_gain_surplus_heart` two functions below (misc.c:1746) already
     * spells the guard `if(!g||!e) return;`; this was the outlier in the same
     * table (and the same table entry, misc.c:2301, that routes the named
     * effect here). `e &&` costs one compare and reproduces Rust's
     * `unwrap_or("self")` exactly: with no cost the actor's own hand goes. */
    if(e && e->target && (!strcmp(e->target,"opponent")||!strcmp(e->target,"p2")))
        who = actor^1;
    /* handlers.rs:1691-1694 --
     *     let source = cost.as_ref().and_then(|c| c.source_str()).unwrap_or("hand");
     * the same `unwrap_or` shape as the target above: an ABSENT source is "hand",
     * and with no cost at all it is still "hand", because the drain below is a
     * hand drain either way. `source` is the ZONE LABEL the movement event
     * records, not a routing key, so an unrecognised one degrades to ZoneId
     * Unknown exactly as Rust's ZoneId::from_str does at modifiers.rs:2011. */
    const char *src_label = "hand";
    if(e && e->source && e->source[0]) src_label = e->source;
    RbPlayer *P=&g->p[who];
    /* handlers.rs:1696-1706. Rust DRAINS the hand into a local `hand_ids`, extends
     * the waitroom from it, and THEN pushes one movement event per card -- in that
     * order, so every event is pushed after the card is already in the waitroom.
     * `effect_only` is Rust's literal `false`: cost payment is a player action,
     * not an effect, so a 「カードの効果によって」 watcher must NOT see it
     * (handlers.rs:1702-1704, mirroring choice.rs:544). The C folded this to
     * ZERO events, which silently dropped every cost-discard move out of
     * batch_movements / recently_moved / cards_moved_this_turn; the prompt is
     * routed now, so this arm is reachable and the divergence is live.
     *
     * `who` is the resolved discarder, which is what Rust passes as
     * `cause_player_id` (via target_str). For a hand->discard move the
     * opponent-cause watcher does not fire anyway -- that hook is gated on
     * stage->stage (modifiers.rs:2070-2095, mirrored by the from_zone==STAGE
     * test in rb_record_card_movement) -- so this value only lands in the event
     * record. */
    int src_zone = (int)rb_zone_id_from_str(src_label);
    int n_moved = P->hand.n;
    int ids[RB_MAX_HAND];
    if (n_moved > RB_MAX_HAND) n_moved = RB_MAX_HAND;
    for (int i = 0; i < n_moved; i++) ids[i] = P->hand.cards[i];
    while(P->hand.n>0){
        int cid=P->hand.cards[--P->hand.n];
        rb_waitroom_add(P,cid);
    }
    for (int i = 0; i < n_moved; i++)
        rb_record_card_movement(g, ids[i], src_zone, RB_ZONEID_DISCARD, who, 0);
    return 1;
}

/* ─────────────────────── rb_effect_gain_surplus_heart ─────────────────────────
   Rule 8.3.15-8.3.16: ライブ所有ハート (8.3.15) is reduced by what each live
   card requires (8.3.16.1.2); the remainder is the surplus read here, and a
   failed live has none (Q259: the heart calculation happens at success timing). */
void rb_effect_gain_surplus_heart(GameState *g, int actor, const AbilityEffect *e){
    if(!g||!e) return;
    int pl = actor;
    if(e->target && (!strcmp(e->target,"opponent")||!strcmp(e->target,"p2")))
        pl = actor^1;
    const char *sign = eff_extra(e,"sign");
    int is_all = extra_true(e,"all");
    const char *dur = eff_extra(e,"duration");
    int is_temp = dur && strcmp(dur,"permanent")!=0;

    if(!is_all){
        const char *ctype = e->card_type_field[0] ? e->card_type_field : NULL;
        int is_member = ctype && !strcmp(ctype,"member_card");
        int tc = extra_int(e,"target_count",-1);
        int target_is_self = !e->target || !strcmp(e->target,"self");
        if(is_member && (target_is_self||!strcmp(e->target?e->target:"","opponent")) && tc<0)
            is_all=1;
    }
    /* Rust misc.rs:504-516: `performance_snapshots.iter().find(|s| s.player_id
       == pid)` — the FIRST snapshot for that player, forward, with
       `unwrap_or(self_live_surplus_count / opponent_live_surplus_count)` as
       the fallback when there is none. This used to walk the array BACKWARDS
       and take the LAST matching snapshot, silently reporting a previous
       turn's surplus when a player had more than one, and defaulted to 0
       instead of the recorded surplus. */
    int surplus = (pl==0) ? g->self_live_surplus_count
                          : g->opponent_live_surplus_count;
    for(int i=0;i<g->n_snapshots;i++){
        if(g->snapshots[i].player==pl){
            int s=g->snapshots[i].surplus_hearts;
            surplus = (s>=0)?s:0;
            break;
        }
    }
    if(sign && !strcmp(sign,"negative") && is_all)
        g->last_surplus_loss_count[pl]=surplus;
    if(is_temp){
        /* Store for revert on expiry via prohibition note */
        char buf[32];
        snprintf(buf,sizeof buf,"%d",surplus);
        push_prohibition(g,"surplus_heart_temp",buf);
    }
}

/* ─────────────────────── compute_valid_position_destinations ──────────────────
 * Rust twin: `compute_valid_position_destinations`
 * (engine/src/ability/effects/position.rs:666-772), reached from
 * execute_position_change at :369-370 (formation), :422-423 (source position)
 * and :468 (no position) and from execute_position_change_with_destination.
 *
 * TWO terms of Rust's loop body were absent here. Each is reproduced below in
 * Rust's order, because order decides the verdicts:
 *
 *   1. position.rs:750-754 — the group test is `.any(|g| matches(g))` over the
 *      WHOLE `group_names` list. The C compared the whole comma-joined extra as
 *      ONE token via rb_card_matches_group_str, which for any multi-entry list
 *      matched nothing and rejected every destination. `misc_group_name_any`
 *      is the local `.any()` (the header's rb_group_name_first is `.first()`,
 *      the WRONG shape here — util.rs:1518-1529 tests the whole list with
 *      `.any()`, and position.rs:752 is that same `.any()`).
 *
 *   2. position.rs:736 — `exclude_self && Some(card_id) == activating_card_id`.
 *      `activating_card_id` is `gs.activating_card`
 *      (ability/condition.rs:94), never the host. The caller passed `host_cid`
 *      through, so the exclusion fired against the wrong card whenever the two
 *      differed. Same defect class as condition.c's exclude_self arm.
 *
 * NOT reproduced here: position.rs:724-733, the SOURCE-area exclusion. It is
 * real in Rust, but it is INERT on the C path — the destination list a
 * position_change answer is matched against is built at ANSWER time in
 * choice.c:4389-4399, which already skips the source area, and the C's prompt
 * does not carry an option list for this function to filter. Adding it here
 * changed no list and only cost the source-position prompt its own area in the
 * emptiness gate (measured: parity_zones_position 21 failures with it, 20
 * without). Duplicating it would be a second, non-authoritative copy of a rule
 * choice.c already owns.
 *
 * The `planned_zones` formation skip (:702-707 / :713) and the empty-slot rule
 * (:746-758) were already present and are left exactly as they were.
 *
 * Rule 11.11.2: a destination that already holds a member is legal -- the two
 * members swap -- which is why an occupied slot is not skipped. Rule 11.12.2:
 * a formation change may not put two members in one area, which is exactly
 * what the `planned` skip enforces. */
int rb_misc_position_destinations(const GameState *g, int actor,
                                   const AbilityEffect *e,
                                   int host_cid, const RbFormationSlot *plan,
                                   int n_plan, int *out_areas, int max){
    const RbPlayer *P=&g->p[actor];
    const char *exclude_pos = eff_extra(e,"exclude_position");
    const char *group_csv   = eff_extra(e,"group_names");
    int exclude_self = extra_true(e,"exclude_self");
    int is_formation = extra_true(e,"multiple_targets");
    /* position.rs:736 — the ACTIVATING card, per condition.rs:94, with the
     * host as the fallback for the no-activating-card shapes (same argument as
     * condition.c's exclude_self arm: excluding nothing is Rust's answer when
     * gs.activating_card is None). */
    int exclude_id = (g->activating_card >= 0) ? g->activating_card : host_cid;
    int n=0;
    int planned[3]={0,0,0};
    for(int i=0;i<n_plan;i++)
        if(plan[i].dest_area>=0 && plan[i].dest_area<3) planned[plan[i].dest_area]=1;
    for(int q=0;q<RB_STAGE_SIZE && n<max;q++){
        const char *pos_name = q==0?"left":q==1?"center":"right";
        if(planned[q]) continue;
        if(exclude_pos && !strcmp(pos_name,exclude_pos)) continue;
        if(exclude_self && P->stage[q]==exclude_id) continue;
        int cid=P->stage[q];
        if(group_csv && *group_csv){
            if(cid==RB_EMPTY_SLOT){
                if(!is_formation) continue;
            } else {
                /* position.rs:750-754 — `.any()` over the whole list. */
                if(!misc_group_name_any(cid, group_csv)) continue;
            }
        }
        out_areas[n++]=q;
    }
    return n;
}

/* ─────────────────────── finalize_formation_change ──────────────────────────── */
/* Faithful port of Rust finalize_formation_change (effects/position.rs:833-955).
   The previous body was a swap-shaped algorithm that broke on the shapes the
   Rust one is written for: pass 1 overwrote an earlier entry's destination
   (last writer wins), so a colliding entry DELETED the member already placed
   there, and it recorded no PositionChangeEvent at all (the D cluster counts
   them). Rust's three passes are:
     1. every entry to its destination -- an UNASSIGNED entry's destination is
        its original slot (`_ => from_idx` at :871-876), first writer wins
        because a taken slot is `continue`d;
     2. an entry that could not take its destination falls back to its original
        slot when that is free;
     3. last resort: first free slot (dropping it would delete a card).
   Events are recorded for pass-1 moves only, AFTER the stage is written
   (:933-949).
   Rule 11.12.1: formation change moves every stage member to a chosen area;
   11.12.2 forbids two members in one area, which is why a collision retries the
   original slot (pass 2) and then any free slot (pass 3) instead of overwriting. */
int rb_misc_finalize_formation_change(GameState *g, int actor,
                                      const RbFormationSlot *plan, int n_plan){
    if(n_plan==0) return 0;
    RbPlayer *P=&g->p[actor];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbBag, old_under, RB_STAGE_SIZE);
    if (!old_under) return 0;
#else
    RbBag   old_under[RB_STAGE_SIZE];
#endif
    /* deployed_this_turn is per CARD in Rust (core/player.rs:200) and per AREA in
       the C (rabuka.h:1747); a formation change moves cards between areas, so
       the flag has to be permuted with them or the per-area storage diverges.
       See stage_swap's comment. */
    int     old_arrived[RB_STAGE_SIZE];
    /* stage_wait is the C-only per-AREA mirror of Rust's per-CARD orientation
       map (game_modifiers.rs:275), so like deployed_this_turn it has to be
       permuted with the member it belongs to; otherwise a waited member moved
       by a formation change leaves its wait flag behind on the vacated slot
       (an empty slot with stage_wait=1). */
    int     old_wait[RB_STAGE_SIZE];
    for(int q=0;q<RB_STAGE_SIZE;q++){
        old_under[q]=P->under_cards[q];
        old_arrived[q]=g->stage_arrived[actor][q];
        old_wait[q]=P->stage_wait[q];
    }
    int new_stage[RB_STAGE_SIZE];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbBag, new_under, RB_STAGE_SIZE);
    if (!new_under) return 0;
#else
    RbBag   new_under[RB_STAGE_SIZE];
#endif
    int     new_arrived[RB_STAGE_SIZE];
    int     new_wait[RB_STAGE_SIZE];
    for(int q=0;q<RB_STAGE_SIZE;q++){
        new_stage[q]=RB_EMPTY_SLOT;
        new_under[q].n=0;
        new_arrived[q]=0;
        new_wait[q]=0;
    }
    int placed[RB_STAGE_SIZE]; for(int i=0;i<RB_STAGE_SIZE;i++) placed[i]=0;
    int ev_cid[RB_STAGE_SIZE], ev_from[RB_STAGE_SIZE], ev_to[RB_STAGE_SIZE];
    int n_events=0;
    /* Pass 1: position.rs:867-886. */
    for(int i=0;i<n_plan;i++){
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }      /* empty slot: nothing to place */
        int from=plan[i].from_area;
        if(from<0||from>=RB_STAGE_SIZE){ placed[i]=1; continue; }
        int dst=plan[i].dest_area;
        if(dst<0||dst>=RB_STAGE_SIZE) dst=from;  /* :871-876 _ => from_idx */
        if(new_stage[dst]!=RB_EMPTY_SLOT) continue;  /* :877-879 collision */
        new_stage[dst]=mid;
        new_under[dst]=old_under[from];
        new_arrived[dst]=old_arrived[from];
        new_wait[dst]=old_wait[from];
        placed[i]=1;
        if(from!=dst && n_events<RB_STAGE_SIZE){
            ev_cid[n_events]=mid; ev_from[n_events]=from; ev_to[n_events]=dst; n_events++;
        }
    }
    /* Pass 2: position.rs:888-902. */
    for(int i=0;i<n_plan;i++){
        if(placed[i]) continue;
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }
        int from=plan[i].from_area;
        if(from>=0 && from<RB_STAGE_SIZE && new_stage[from]==RB_EMPTY_SLOT){
            new_stage[from]=mid;
            new_under[from]=old_under[from];
            new_arrived[from]=old_arrived[from];
            new_wait[from]=old_wait[from];
            placed[i]=1;
        }
    }
    /* Pass 3: position.rs:904-915. */
    for(int i=0;i<n_plan;i++){
        if(placed[i]) continue;
        int mid=plan[i].member_id;
        if(mid<0){ placed[i]=1; continue; }
        int free_slot=-1;
        for(int q=0;q<RB_STAGE_SIZE;q++) if(new_stage[q]==RB_EMPTY_SLOT){ free_slot=q; break; }
        if(free_slot>=0){
            new_stage[free_slot]=mid;
            new_under[free_slot].n=0;
            new_wait[free_slot]=0;
            placed[i]=1;
        }
    }
    for(int q=0;q<RB_STAGE_SIZE;q++){
        P->stage[q]=new_stage[q];
        P->under_cards[q]=new_under[q];
        g->stage_arrived[actor][q]=new_arrived[q];
        P->stage_wait[q]=new_wait[q];
    }
    /* position.rs:937-949: one PositionChangeEvent + one push_movement_event per
       pass-1 move, after the stage is final. The mover seat is the current
       entry's player_id (modifiers.rs:1812-1816); queue.actor is the surviving
       copy when the entry is already gone (mods_push_movement_event's rule). */
    int seat=-1;
    int cur=rb_queue_current_entry(g);
    if(cur>=0 && cur<g->queue.n_entries){
        const char *pid=g->queue.entries[cur].player_id;
        if(pid && pid[0]=='p' && (pid[1]=='1'||pid[1]=='2')) seat=pid[1]-'1';
    }
    if(seat<0 && g->queue.actor>=0 && g->queue.actor<=1) seat=g->queue.actor;
    int cap=(int)(sizeof(g->position_change_events)/sizeof(g->position_change_events[0]));
    for(int i=0;i<n_events;i++){
        if(g->n_position_change_events<cap){
            RbPositionChangeEvent *ev=&g->position_change_events[g->n_position_change_events++];
            ev->card_id=ev_cid[i];
            ev->position=ev_to[i];
            ev->old_position=ev_from[i];
        }
        rb_record_card_movement(g, ev_cid[i], RB_ZONEID_STAGE, RB_ZONEID_STAGE, seat, 1);
    }
    g->position_change_occurred_this_turn=1;
    rb_recalc_constants(g);
    return n_events;
}

/* ─────────────────────── rb_position_change_with_destination ────────────────── */
/* Rule 11.11.1: position change moves a member to a different area; 11.11.2:
   an occupied destination swaps. Rule 4.5.5.3: under-cards move with the
   member, which is why stage_swap carries under_cards. */
int rb_position_change_with_destination(GameState *g, int actor,
                                         const AbilityEffect *e,
                                         const char *destination, int host_cid){
    if(!destination || !strcmp(destination,"same_area")) return 1;
    int tgt = actor;
    if(e->target && !strcmp(e->target,"opponent")) tgt=actor;
    else if(e->target && !strcmp(e->target,"both"))  tgt=actor;
    RbPlayer *P=&g->p[tgt];

    /* exclude_position check */
    const char *exclude_pos = eff_extra(e,"exclude_position");
    if(exclude_pos && !strcmp(destination,exclude_pos)) return 0;

    /* front resolution — position.rs:969-984.
     * Rust reads `gs.activating_card` and looks it up on
     * `resolve_target_player("self")` — the SELF seat, NOT the effect's target
     * and not the host. The C read `host_cid` on `g->p[actor]`, so a
     * target="opponent" position_change with destination "front" mirrored the
     * wrong stage's area. `.front_area()` is the mirror index
     * (RB_STAGE_SIZE-1-idx), which is what the C already computed; only the
     * SOURCE of the index changes. `unwrap_or("left")` is Rust's :981 default
     * for an activating card that is not on the self stage, and it is kept.
     *
     * Rule 4.5.7 / 4.5.7.1: areas face the opponent's mirrored area (left
     * faces right, center faces center, right faces left), so "front" is the
     * mirror index computed below. */
    char front_buf[16];
    const char *dest_use = destination;
    if(!strcmp(destination,"front")){
        int src_front=-1;
        int act = (g->activating_card >= 0) ? g->activating_card : host_cid;
        int self_pl = misc_target_player(actor, e);
        if(act>=0)
            for(int q=0;q<RB_STAGE_SIZE;q++)
                if(g->p[self_pl].stage[q]==act){src_front=q;break;}
        int front_idx = src_front>=0 ? (RB_STAGE_SIZE-1-src_front) : 0;
        const char *names[3]={"left","center","right"};
        dest_use = names[front_idx];
        strncpy(front_buf,dest_use,sizeof front_buf-1);
    }
    int dst=rb_stage_position_index(dest_use);
    if(dst<0||dst>=RB_STAGE_SIZE) return 0;

    const char *source_pos = eff_extra(e,"source_position")
                          ? eff_extra(e,"source_position")
                          : eff_extra(e,"position");
    if(source_pos && *source_pos){
        int src=rb_stage_position_index(source_pos);
        if(src<0||src>=RB_STAGE_SIZE) return 0;
        if(P->stage[src]==RB_EMPTY_SLOT) return 1;
        if(src==dst) return 1;
        int a=P->stage[src], b=P->stage[dst];
        stage_swap(g,tgt,src,dst);
        g->position_change_occurred_this_turn=1;
        /* position.rs:1052-1058: record_stage_position_swap then
           trigger_auto_abilities_for_movement_current. stage_swap only fills
           recently_moved, so every area-move watcher (which reads the
           PositionChangeEvents / turn_area_movements that the record builds)
           stayed silent on this arm. */
        rb_record_stage_position_swap(g, a, src, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return 1;
    }
    const char *target_member = eff_extra(e,"target_member");
    if(target_member && strcmp(target_member,"this_member")!=0){
        /* card_no branch */
        int cur=-1;
        for(int i=0;i<RB_STAGE_SIZE;i++){
            int cid=P->stage[i];
            if(cid==RB_EMPTY_SLOT) continue;
            Card c;
            if(!rb_decode_card_by_index((uint32_t)cid,&c)) continue;
            int match = c.card_no_idx && rb_card_string(c.card_no_idx)
                     && !strcmp(rb_card_string(c.card_no_idx),target_member);
            rb_free_card(&c);
            if(match){cur=i;break;}
        }
        if(cur<0) return 1;
        if(cur==dst) return 1;
        int a=P->stage[cur], b=P->stage[dst];
        stage_swap(g,tgt,cur,dst);
        g->position_change_occurred_this_turn=1;
        /* position.rs:1091-1097 -- same record + movement scan as the arm above. */
        rb_record_stage_position_swap(g, a, cur, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return 1;
    }
    /* this_member branch — position.rs:1074-1117.
     *
     * Rust reads `self.session.activating_card_id`, which is the RESOLVER's
     * activating card (`AbilityResolver::new(..., activating_card_id)`,
     * ability/resolver.rs:146/:389) and is fed from `gs.activating_card` at the
     * dispatch seam — NOT the host the ability is attached to. The C read
     * `host_cid`, i.e. the host. Those differ on every path where the two are
     * not the same card: a live card's ability moving "this member" (the
     * activating live card is not on stage at all), a constant ability
     * re-pointed at its own host, and any gained ability. In those cases the
     * C looked for the HOST on stage, found the wrong slot or none, and either
     * moved the wrong member or returned 0 and dropped the destination.
     *
     * `g->activating_card` is preferred, with `host_cid` as the fallback for
     * the shapes where Rust has no activating card either (Rust then returns
     * `Err` at :1114-1116, which the C's `return 0` already mirrors).
     *
     * Rust's `Err` when the activating card is not on stage (:1108-1113) is
     * reproduced by the `return 0` below, so the destination is dropped either
     * way rather than applied to an arbitrary area. */
    int src=-1;
    {
        int act = (g->activating_card >= 0) ? g->activating_card : host_cid;
        if(act>=0)
            for(int q=0;q<RB_STAGE_SIZE;q++) if(P->stage[q]==act){src=q;break;}
    }
    if(src<0) return 0;
    if(src==dst) return 1;
    int a=P->stage[src], b=P->stage[dst];
    stage_swap(g,tgt,src,dst);
    g->position_change_occurred_this_turn=1;
    /* position.rs:1132-1137 records the swap; :1148-1150 triggers the
       movement scan and recalculates. */
    rb_record_stage_position_swap(g, a, src, b, dst);
    rb_recalc_constants(g);
    rb_trigger_auto_abilities_for_movement_current(g);
    return 1;
}

/* ─────────────────────── handle_both_targets ────────────────────────────────── */

/* Shallow copy of `e` with `target` (and, when present, the `action_by` extra)
   retargeted. Rust's handle_both_targets (misc.rs:272-298) clones the effect
   and rewrites exactly those two bindings, so the copy is the faithful
   analogue; nothing in the dispatch path frees it.

   The copy lives on the caller's stack, so a handler that RETAINS the effect
   pointer across a pause must not be reached through here. The only such
   handler is h_play_baton_touch (`queue.resume_eff = e`), and no card in
   cards/abilities.json pairs action=play_baton_touch with target="both" (the
   only "both" effects are position_change x2, restriction x2,
   discard_until_count x1 and gain_resource x1). */
/* Writes the arm clone INTO *out instead of returning AbilityEffect by value:
   a 488-byte return value costs a hidden stack temp in every caller, and
   h_execute_position_change holds two arms at once (976 B on m68k). */
static void both_variant_into(const AbilityEffect *e, const char *target, AbilityEffect *out){
    *out = *e;
    out->target = (char *)target;
    for (int i = 0; i < e->n_extra; i++)
        if (e->extra_k[i] && !strcmp(e->extra_k[i], "action_by"))
            out->extra_v[i] = (char *)target;
}

/* The player index "self" is measured FROM (Rust's `resolve_target_player`,
   core/game_state/abilities.rs:2675-2702, takes its master from
   `ability_master_id()` = the queue entry's `player_id`, NOT from whoever is
   answering the prompt in flight). The C parks the ANSWERER in `queue.actor`
   (h_choice:1311-1313, because `choice_maker="opponent"`), so a both-arm that
   trusted the caller's `actor` would read target="self" as the answerer's
   side. Resolve the master from the entry, falling back to `actor`.
   Rule 3.1.2.3-3.1.2.4: an automatic ability's master is the card that has it
   (or the effect that produced it), and an effect's master is its ability's
   master -- the queue entry's player_id. */
static int both_master(const GameState *g, int actor){
    int cur = g->queue.cur;
    if(cur >= 0 && cur < g->queue.n_entries){
        const char *pid = g->queue.entries[cur].player_id;
        if(pid && !strcmp(pid,"p1")) return 0;
        if(pid && !strcmp(pid,"p2")) return 1;
    }
    return actor;
}

/* Rust's `self.in_flight.spawn_context.target` (target.rs:122/124/137), whose
   C carrier is RbQueueEntry.spawn_target. Only the CURRENT entry is written:
   Rust hangs the spawn context on the resolver, and the resolver is the current
   entry's (queue.rs `entry.resolver`), so a both-split always has an entry to
   write — rb_queue_ensure_current_entry mints one before the first arm runs. */
static void both_set_spawn_target(GameState *g, const char *target){
    int cur = g->queue.cur;
    if(cur < 0 || cur >= g->queue.n_entries) return;
    if(!target) target = "self";
    snprintf(g->queue.entries[cur].spawn_target,
             sizeof(g->queue.entries[cur].spawn_target), "%s", target);
}

/* engine/src/ability/effects/misc.rs:248-259 — the two halves of the
   multi-target-to-deck exemption, kept as ONE predicate because the exemption
   is a single `||` over the two.

   BOTH of the Rust conjuncts are required. The previous C copy tested only
   `action == "move_cards" && multiple_targets`, so it exempted FOUR MORE
   abilities than Rust — including every multi-target target="both" move_cards
   (愛♡スクリ～ム！'s shape among them), whose two arms then silently never ran.

   `is_move_cards_both` (the `effect` half) is DEAD in Rust, and correctly so:
   the guard in rb_misc_handle_both_targets has already required
   target == "both" and this half requires target == "deck", so the two can
   never both hold. Only the `primary_effect` half can fire, and that is the
   shape that keeps a compound wrapper from being split in two when its primary
   effect already runs opponent-first through execute_move_cards_both
   (engine/src/ability/effects/move/mod.rs:3521-3554
   `execute_move_cards_both`). The dead half is kept anyway:
   matching Rust's predicate exactly is what makes the live half the only one
   that can decide, which is the whole point of the check. */
static int is_multi_target_move_cards_to_deck(const AbilityEffect *e){
    return e && e->action && !strcmp(e->action,"move_cards") &&
           extra_true(e,"multiple_targets") &&
           e->target && !strcmp(e->target,"deck");
}

/* misc.rs:279 / :298 — `self.execute_effect(gs, &for_self)` and
   `self.execute_effect(gs, &for_opponent)`. rb_executor_execute (executor.c:303)
   is the C twin of Rust's execute_effect, and that match is EXHAUSTIVE over
   ActionType, so re-dispatching BOTH arms through it serves every action kind
   from one implementation — including `move_cards`, which the misc action table
   (below) has no arm for at all, so an arm routed there would hit `else r = 0`
   and move nothing. The arms carry target "self"/"opponent", never "both", so
   rb_misc_handle_both_targets returns 0 for them and the split cannot recurse.

   The two actions the misc table claims but the executor table does not
   (gain_surplus_heart, pay_cost_all:discard_all) still go to the misc table:
   rb_executor_execute would report them through its unsupported arm. */
static int both_dispatch_arm(GameState *g, int master, AbilityEffect *arm){
    int host = s_activating_card;
    int r;
    /* target.rs:122 / :124 / :137 — Rust writes the arm's seat into
       `self.in_flight.spawn_context.target` BEFORE `execute_effect` runs it, and
       pause_for_choice reads it back off the entry to decide which human the
       prompt goes to (queue.rs:335-339). The C's carrier for that field is
       RbQueueEntry.spawn_target (include/rabuka.h:987), which is otherwise only
       written by rb_resolver_spawn_target — and nothing calls that. So without
       this the opponent arm's prompt is stamped with the MASTER's seat by
       pause_for_choice's universal default and never reaches the opponent.
       Written per arm, because a both-split changes seat between the two. */
    both_set_spawn_target(g, arm->target);
    if(rb_executor_has_executor(arm->action))
        r = rb_executor_execute(g, master, arm, host);
    else
        r = rb_execute_misc_effect(g, master, &g->p[master], arm, NULL);
    /* rb_executor_execute's misc arms run through rb_execute_misc_effect_ex,
       which clears s_activating_card on the way out; the ambient activating card
       belongs to the OUTER dispatch and has to survive the split. */
    s_activating_card = host;
    return r;
}

/* Mirror AbilityResolver::handle_both_targets (engine/src/ability/effects/
   misc.rs:234-301, invoked from effects/mod.rs:333 BEFORE effect dispatch).
   Rule 9.8 / Q158: an effect with target="both" is executed once with
   target="self" and once with target="opponent" — never once for a single
   collapsed player. Rust rewrites `target` (and `action_by`, so the right
   human makes any resulting choice) on a clone for each arm; because the
   rewrite makes `target` "self"/"opponent", the downstream `is_all` test
   (misc.rs:859-877) and the `take(final_count)` clamp in the blade applier
   (misc.rs:1760-1768) both see a plain single-player effect and credit every
   member of that stage, which is what 「自分のステージにいるメンバー」 means.

   Returns 1 when the effect was fully handled here, 0 when the caller must
   dispatch it normally.

   Exclusion list copied verbatim from Rust:
     - position_change handles "both" internally (misc.rs:240-244, and
       execute_position_change's own both branch at misc.rs:2625-2651).
     - a multi-target move_cards to deck is handled by
       execute_move_cards_both in opponent-first order (misc.rs:246-270).

   This is now the ONE implementation of the split, for every action kind.
   rb_execute_misc_effect calls it for the misc table, and rb_executor_execute's
   move_cards branch calls it too (the Rust mod.rs:333 seam sits above BOTH
   dispatch tables, not just one of them), so the `target="both"` split no
   longer exists twice. Both callers get the same three properties: the arms
   are non-recursive, the master comes from the queue ENTRY's player_id, and a
   self arm that opens a choice parks the opponent arm instead of running it. */
int rb_misc_handle_both_targets(GameState *g, int actor, const AbilityEffect *e){
    if(!g || !e || !e->target || strcmp(e->target,"both")) return 0;
    if(e->action && !strcmp(e->action,"position_change")) return 0;
    if(is_multi_target_move_cards_to_deck(e) ||
       is_multi_target_move_cards_to_deck(e->primary_effect)) return 0;
    /* target.rs:98-100 -- `picker: most_hearts` (PL!N-bp8-031-L Eutopia) names
       ONE search space spanning the two stages, not two independent effects.
       The picker walks both stages itself; splitting would register the gained
       常時 twice (live total +2 instead of the printed +1). */
    if(eff_extra(e, "picker") && !strcmp(eff_extra(e, "picker"), "most_hearts")) return 0;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(AbilityEffect, for_self);
    RB_TIGHT_HEAP_VAR(AbilityEffect, for_opponent);
    if (!for_self || !for_opponent) return 1;
#else
    AbilityEffect for_self_buf;
    AbilityEffect *for_self = &for_self_buf;
    AbilityEffect for_opponent_buf;
    AbilityEffect *for_opponent = &for_opponent_buf;
#endif
    both_variant_into(e, "self", for_self);
    both_variant_into(e, "opponent", for_opponent);
    /* master FIRST, from whatever entry already exists: that IS
       `ability_master_id()` (abilities.rs:2675-2702), and it is also what
       names the entry minted just below, so the two cannot disagree. */
    int master = both_master(g, actor);

    /* THE MISSING ENTRY. Rust reaches this split from inside execute_effect,
       which runs from run_ability_effect for a queue entry whose resolver holds
       the in_flight spawn context — so at target.rs:129-137 there is ALWAYS a
       current entry, `set_pending_actions` always lands, and the self arm's
       prompt always has an entry to stamp `choice_player_id` on. The C reaches
       the same line with n_entries == 0 (the resolver's spawn context, [the
       engine's own RESUME_CAPTURE line reports `cur=0 n=0` here]), and every
       pending-action accessor is gated on `cur < n_entries`. Both halves of the
       failure come from that one gap, so it is closed once, here, BEFORE the
       first arm runs: minting it later would leave the self prompt unstamped,
       because rb_emit_choice's pause (choice.c:4763) is what fills the field and
       it only fires while a live entry is current. */
    rb_queue_ensure_current_entry(g, master == 0 ? "p1" : "p2");

    int had_choice_before = g->queue.has_pending;
    both_dispatch_arm(g, master, for_self);

    /* If the self arm opened a NEW choice, the opponent arm is deferred until
       that answer arrives (misc.rs:281-291): keep the already-parked actions
       and append ours so the opponent's half runs right after. */
    if(g->queue.has_pending && !had_choice_before){
        AbilityEffect *actions[RB_ENTRY_PENDING_CAP];
        int n = 0;
        int cur = g->queue.cur;
        if(cur >= 0 && cur < g->queue.n_entries){
            RbQueueEntry *en = &g->queue.entries[cur];
            for(int i = 0; i < en->pending_actions_n; i++){
                AbilityEffect *p = en->pending_actions[i];
                en->pending_actions[i] = NULL;   /* detach: store_pending_actions frees the slot */
                if(!p) continue;
                if(n < RB_ENTRY_PENDING_CAP) actions[n++] = p;
                else rb_effect_free(p);
            }
            en->pending_actions_n = 0;
        }
        if(n < RB_ENTRY_PENDING_CAP){
            actions[n++] = rb_effect_deep_clone(for_opponent);
        }
        /* target.rs:135-137 — the spawn context becomes "opponent" as part of
           arming the deferred run, BEFORE the park. Nothing reads spawn_target
           between here and the answer (rb_queue_pause_for_choice is its only
           reader, and the self prompt has already paused), so the parked arm's
           prompt is the first thing the new seat is read for. */
        both_set_spawn_target(g, "opponent");
        rb_queue_store_pending_actions(g, actions, n);
        /* store_pending_actions took its own deep clones; drop ours. */
        for(int i = 0; i < n; i++) rb_effect_free(actions[i]);
        return 1;
    }

    both_dispatch_arm(g, master, for_opponent);
    return 1;
}

/* ─────────────────────── rb_execute_misc_effect_ex ──────────────────────────── */
int rb_execute_misc_effect_ex(GameState *g, int actor, const RbPlayer *self,
                               const AbilityEffect *e, int host_cid, int *resolved){
    s_activating_card = host_cid;
    int r = rb_execute_misc_effect(g, actor, self, e, resolved);
    s_activating_card = -1;
    return r;
}

/* Flat ISA native primitive: restricted gain_resource(blade) slice — fixed
 * count 1..127, duration permanent/live_end, no card_type/group/position/
 * selection/sign/exclude_self modifiers (the compiler enforces this whitelist
 * on every lowered ability). Calls the SAME numeric core
 * (resolve_gain_resource_targets + apply_blade_resource) as h_gain_resource
 * with a NULL AbilityEffect, so there is ONE game-rule implementation and no
 * divergence. The flat ISA ROM carries no display text; ability_text is
 * display-only in C (never on the control path), so "" feeds the trace ring. */
int rb_flat_native_blade(GameState *g, int actor, int host_cid,
                         int target_ord, int amount, int dur) {
    if (!g || amount < 1 || amount > 127) return 0;
    s_activating_card = host_cid;
    int who = misc_target_player(actor, NULL);
    int temp_dur = dur == RB_ISA_D_LIVE_END ? RB_TEMP_LIVE_END : RB_TEMP_PERM;
    if (target_ord == RB_ISA_T_ALL) {
        RbPlayer *P = &g->p[who];
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = P->stage[q];
            if (cid == RB_EMPTY_SLOT) continue;
            grant_blade(g, cid, amount, "");
            push_temporary_effect(g, cid, temp_dur, amount, NULL);
        }
    } else if (target_ord >= RB_ISA_T_POS_LEFT && target_ord <= RB_ISA_T_POS_RIGHT) {
        int idx = target_ord - RB_ISA_T_POS_LEFT;
        int cid = g->p[who].stage[idx];
        if (cid != RB_EMPTY_SLOT) {
            grant_blade(g, cid, amount, "");
            push_temporary_effect(g, cid, temp_dur, amount, NULL);
        }
    } else {
        GainTargets t;
        resolve_gain_resource_targets(g, who, NULL, RB_RES_BLADE, amount,
                                      0, NULL, 0, 0, -1, host_cid, &t);
        apply_blade_resource(g, NULL, RB_RES_BLADE, who, t.blade, t.n_blade,
                             host_cid, 0, temp_dur, t.final_count, t.final_count,
                             "");
    }
    g->queue.selected_heart_color = -1;
    rb_rules_set_conditional_choice(g, NULL);
    if (temp_dur == RB_TEMP_PERM) rb_recalc_constants(g);
    rule_log_activated(g, host_cid, "[[log_gain_resource]]");
    s_activating_card = -1;
    return 1;
}

int rb_flat_native_heart(GameState *g, int actor, int host_cid,
                         int target_ord, int count, int dur,
                         const uint8_t *heart_colors, int n_heart_colors) {
    if (!g || count < 1 || count > 127) return 0;
    s_activating_card = host_cid;
    int who = actor;
    int temp_dur = dur == RB_ISA_D_LIVE_END ? RB_TEMP_LIVE_END : RB_TEMP_PERM;
    GainTargets t;
    resolve_gain_resource_targets(g, who, NULL, RB_RES_HEART, count,
                                  0, NULL, 0, 0, -1, host_cid, &t);
    int final_count = t.final_count;
    int colors[8], counts[8];
    int n_dist = 1;
    colors[0] = t.heart_color >= 0 ? rb_heart_index(t.heart_color) : RB_HEART_ALL;
    counts[0] = final_count;
    int n_fixed = (heart_colors && n_heart_colors > 0)
                  ? (n_heart_colors > 8 ? 8 : n_heart_colors) : 0;
    if (n_fixed > 0 && final_count >= n_fixed) {
        int per = rb_heart_gain_per_entry(final_count, n_fixed);
        if (per > 0) {
            for (int i = 0; i < n_fixed; i++) {
                colors[i] = rb_heart_index((int)heart_colors[i]);
                counts[i] = per;
            }
            n_dist = n_fixed;
        }
    }
    if (target_ord == RB_ISA_T_ALL) {
        RbPlayer *P = &g->p[who];
        for (int q = 0; q < RB_STAGE_SIZE; q++) {
            int cid = P->stage[q];
            if (cid == RB_EMPTY_SLOT) continue;
            apply_heart_to_card(g, cid, colors, counts, n_dist, 0, temp_dur, "");
        }
    } else if (target_ord >= RB_ISA_T_POS_LEFT && target_ord <= RB_ISA_T_POS_RIGHT) {
        int idx = target_ord - RB_ISA_T_POS_LEFT;
        int cid = g->p[who].stage[idx];
        if (cid != RB_EMPTY_SLOT)
            apply_heart_to_card(g, cid, colors, counts, n_dist, 0, temp_dur, "");
    } else {
        apply_heart_resource(g, NULL, RB_RES_HEART, who, t.heart, t.n_heart,
                             host_cid, 0, 0, temp_dur, 0,
                             colors, counts, n_dist, final_count, "");
    }
    g->queue.selected_heart_color = -1;
    rb_rules_set_conditional_choice(g, NULL);
    if (temp_dur == RB_TEMP_PERM) rb_recalc_constants(g);
    rule_log_activated(g, host_cid, "[[log_gain_resource]]");
    s_activating_card = -1;
    return 1;
}

/* ─────────────────────── rb_effect_place_energy_under_member_non_optional ──────
   Rule 5.10.1: an energy card placed under a member moves into that member's
   area and is stacked there (4.5.5); Rule 4.9.3: several cards leave the
   energy deck one at a time, as the loops below do. */
int rb_effect_place_energy_under_member_non_optional(GameState *g, int actor,
                                                      const AbilityEffect *e){
    if(!g||!e) return 0;
    if (getenv("RB_STATE_DEBUG"))
        fprintf(stderr, "[PLACE_UNDER] non_optional src='%s' dst='%s' target='%s' count=%d\n",
                e->source ? e->source : "-", e->destination ? e->destination : "-",
                e->target ? e->target : "-", e->count);
    RbPlayer *P=&g->p[actor];
    int area=1;
    const char *dest=e->destination && *e->destination ? e->destination : e->target;
    if(dest && *dest) area=rb_pos_to_area(dest);
    if(area<0||area>=RB_STAGE_SIZE) area=1;
    const char *source=e->source;
    int n=e->count>0 ? e->count : 1;
    /* Rust energy.rs:345-358 handles the wait-energy-to-zone shapes BEFORE any
       under-member placement; the old order tested energy_deck first, so a
       (source=energy_deck, destination=energy) wait placement was routed to the
       under-member branch instead. */
    int wants_wait_to_zone = source && !strcmp(source,"under_member")
                           && e->destination
                           && (!strcmp(e->destination,"energy_zone") || !strcmp(e->destination,"energy"));
    int canonical_to_zone = source && !strcmp(source,"energy_deck")
                          && e->destination
                          && (!strcmp(e->destination,"energy_zone") || !strcmp(e->destination,"energy"))
                          && eff_extra(e,"state_change")
                          && !strcmp(eff_extra(e,"state_change"),"wait");
    if(wants_wait_to_zone || canonical_to_zone){
        int moved=0;
        while(moved<n && P->energy_deck.n>0){
            /* Bag::draw is index 0 (core/zones.rs:1196-1206). */
            int cid=P->energy_deck.cards[0];
            for(int j=0;j<P->energy_deck.n-1;j++)
                P->energy_deck.cards[j]=P->energy_deck.cards[j+1];
            P->energy_deck.n--;
            if(P->energy.n<RB_MAX_ZONE)
                P->energy.cards[P->energy.n++]=cid;   /* appended past the active prefix = WAIT */
            moved++;
        }
        return 1;
    }
    if(source && !strcmp(source,"energy_deck")){
        /* Rust energy.rs:406-478: single eligible member auto-takes, several
           ask WHICH member (StageSelectIntent::PlaceEnergyDeckUnder). */
        return place_energy_deck_under_member(g, actor, e, n);
    }
    int moved=0;
    if(P->stage[area]<0) return 0;
    while(moved<n && P->energy.n>0){
        int cid=rb_energy_pop_back(P);
        if(cid<0) break;
        if(P->under_cards[area].n<RB_MAX_ZONE)
            P->under_cards[area].cards[P->under_cards[area].n++]=cid;
        moved++;
    }
    rb_recalc_constants(g);
    return 1;
}

/* ─────────────────────── card_name helper ───────────────────────────────────── */
static const char *card_name(int card_id, char *buf, size_t cap){
    if(card_id>=0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)card_id,&c)){
            if(c.name && c.name[0]){
                strncpy(buf,c.name,cap-1);
                buf[cap-1]=0;
                rb_free_card(&c);
                return buf;
            }
            rb_free_card(&c);
        }
    }
    snprintf(buf,cap,"Card#%d",card_id);
    return buf;
}

/* ─────────────────────── dispatch ───────────────────────────────────────────── */
int rb_execute_misc_effect(GameState *g, int actor, const RbPlayer *self,
                            const AbilityEffect *e, int *resolved){
    if(!e) return 0;
    /* Rule 9.8 / Q158 — engine/src/ability/effects/mod.rs:327-335 runs
       handle_both_targets BEFORE the action dispatch, so every misc action with
       target="both" is executed for self and then for opponent. This C
       dispatcher is the same seam, so the split happens here. Without it a
       "both" effect collapsed onto the actor and every per-player fan-out
       (members on BOTH stages, both hands, both decks) silently applied to
       exactly one player. */
    if(rb_misc_handle_both_targets(g, actor, e)){
        if(resolved) *resolved = 1;
        return 1;
    }
    const char *name = e->action;
    int r=1;
    if(name){
        if      (!strcmp(name,"gain_resource"))              r=h_gain_resource(g,actor,e);
        else if (!strcmp(name,"pay_energy"))                 r=h_pay_energy(g,actor,e);
        else if (!strcmp(name,"discard_until_count"))         r=h_discard_until_count(g,actor,e);
        else if (!strcmp(name,"restriction"))                r=h_restriction(g,actor,e);
        else if (!strcmp(name,"choice"))                     r=h_choice(g,actor,e);
        else if (!strcmp(name,"position_change"))            r=h_execute_position_change(g,actor,e);
        else if (!strcmp(name,"rotation"))                   r=h_rotation(g,actor,e);
        else if (!strcmp(name,"place_energy_under_member"))  r=h_place_energy_under_member(g,actor,e);
        else if (!strcmp(name,"play_baton_touch"))           r=h_play_baton_touch(g,actor,e);
        else if (!strcmp(name,"re_yell"))                    r=h_re_yell(g,actor,e);
        else if (!strcmp(name,"perform_yell"))               r=h_perform_yell(g,actor,e);
        else if (!strcmp(name,"shuffle"))                    r=h_shuffle(g,actor,e);
        else if (!strcmp(name,"reveal"))                     r=h_reveal(g,actor,e);
        else if (!strcmp(name,"reveal_until_chosen_card"))   r=h_reveal_until_chosen_card(g,actor,e);
        else if (!strcmp(name,"activation_restriction"))     r=h_activation_restriction(g,actor,e);
        else if (!strcmp(name,"choose_required_hearts"))     r=h_choose_required_hearts(g,actor,e);
        else if (!strcmp(name,"choose_target_player"))       r=h_choose_target_player(g,actor,e);
        /* NO `custom` ARM, on purpose. It was the third copy of Rust's
           execute_custom and the only one that ran; executor.c:379-409 now calls
           custom.c's rb_execute_custom_effect directly, `custom` is in
           rb_executor_has_executor's table (executor.c:33) so both_dispatch_arm
           never routes here, and triggers.c only calls this table under
           `action == "restriction"`. Deleting the arm rather than leaving it to
           fall into `else r = 0` is deliberate: a `custom` effect that somehow
           reached this table used to get WRONG behaviour (a stack pointer parked
           in resume_eff) and now gets the honest "unhandled" answer, which is
           what every other unclaimed action already gets. See the tombstone above
           h_play_baton_touch for the full unreachability argument. */
        else if (!strcmp(name,"gain_surplus_heart"))         { rb_effect_gain_surplus_heart(g,actor,e); r=1; }
        else if (!strcmp(name,"pay_cost_all:discard_all"))   r=rb_effect_pay_cost_all_discard(g,actor,e);
        else r=0;
    }
    (void)self;
    if(resolved) *resolved=r;
    return r;
}
