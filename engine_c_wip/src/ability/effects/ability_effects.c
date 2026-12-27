#include "rabuka.h"

#include <stdlib.h>
#include <stdio.h>
#include <string.h>


/* `self_target` reaches the effect through ONE of two decoder routes: the
   string-tagged wire key is copied into `self_target_field` (vm.c), while the
   bool-tagged wire key falls through to the generic extras table as the string
   "true". Rust's `AbilityEffect::is_self_target` sees both, so read both —
   mirroring score.c, which already accepts either form. */
static int effect_is_self_target(const AbilityEffect *effect)
{
    if (!effect) return 0;
    if (effect->self_target_field[0] && !strcmp(effect->self_target_field, "true"))
        return 1;
    const char *v = rb_effect_extra(effect, "self_target");
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

static void translated_log(GameState *g, int actor, const char *text)
{
    if (!g) return;
    char line[256];
    snprintf(line, sizeof(line), "P%d %s", actor + 1, text ? text : "");
    rb_log_push_verdict(line, "rule_log", 1);
}

/* group_names is a comma-joined CSV of names, not a single token.
 *   ae_group_matches_csv_any: ANY entry matches (loops over the list).
 *   ae_group_name_first: the FIRST name only (stamped onto a Choice). */
static int ae_group_matches_csv_any(int cid, const char *group_csv)
{
    if (!group_csv || !*group_csv) return 1;
    const char *names[16];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, store, 16, 64);
    if (!store) return 0;
#else
    char store[16][64];
#endif
    int n = 0;
    const char *p = group_csv;
    while (*p && n < 16) {
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        if (len >= 64) len = 63;
        memcpy(store[n], p, len);
        store[n][len] = '\0';
        names[n] = store[n];
        n++;
        if (!comma) break;
        p = comma + 1;
    }
    return rb_card_matches_any_group(cid, names, n);
}

static const char *ae_group_name_first(const char *group_csv, char *buf, size_t bufsz)
{
    if (!group_csv || !*group_csv) return NULL;
    const char *comma = strchr(group_csv, ',');
    size_t len = comma ? (size_t)(comma - group_csv) : strlen(group_csv);
    if (!buf || bufsz == 0) return group_csv;
    if (len >= bufsz) len = bufsz - 1;
    memcpy(buf, group_csv, len);
    buf[len] = '\0';
    return buf;
}

/* Rule 9.9.1.2: gaining an ability is an ability-granting 継続効果 (9.2.1.2),
   applied in the 9.9.1 layer order and valid only for its stated duration. */
int rb_translated_execute_gain_ability_effect(GameState *g, int actor,
                                                AbilityEffect *effect, int host_cid)
{
    if (!g || !effect) return 0;
    /* Debug trace (tests assert on it). card_type_field / self_target_field
       are char arrays: print them whole, never [0]. */
    fprintf(stderr, "[DBG_GAIN] actor=%d host=%d act_card=%d act=%s ag=%s gat=%s ge=%s ge_act=%s ge_tgt=%s ge_cnt=%d src=%s ct=%s gn=%s self_tgt=%s nsel=%d cond=%d\n",
            actor, host_cid, g->activating_card, rb_effect_action_str(effect)?rb_effect_action_str(effect):"-",
            rb_effect_extra(effect,"ability_gain")?:"-",
            rb_effect_extra(effect,"ability_gain_trigger")?:"-",
            effect->gained_effect?"yes":"no",
            (effect->gained_effect&&rb_effect_action_str(effect->gained_effect))?rb_effect_action_str(effect->gained_effect):"-",
            (effect->gained_effect&&effect->gained_effect->target)?effect->gained_effect->target:"-",
            effect->gained_effect?effect->gained_effect->count:-99,
            rb_effect_source_str(effect)?rb_effect_source_str(effect):"-", effect->card_type_field,
            rb_effect_extra(effect,"group_names")?:"-",
            effect->self_target_field,
            g->n_selected_cards, effect->has_condition);
    if (effect->gained_effect) {
        const AbilityEffect *gi = effect->gained_effect;
        fprintf(stderr, "[DBG_GAIN_INNER] count=%d target=%s action=%s value=%s nex=%d\n",
                gi->count, gi->target?gi->target:"-", rb_effect_action_str(gi)?rb_effect_action_str(gi):"-",
                rb_effect_extra(gi, "value")?:"-", rb_effect_extra_count(gi));
        for (int i = 0; i < rb_effect_extra_count(gi); i++)
            fprintf(stderr, "[DBG_GAIN_INNER_KV] %s = %s\n",
                    rb_effect_extra_key_at(gi, i)?rb_effect_extra_key_at(gi, i):"-",
                    rb_effect_extra_value_at(gi, i)?rb_effect_extra_value_at(gi, i):"-");
    }
    /* ability_ops.rs:59-113: the parser stamps select_stage_members when the
       outer clause names stage members as the recipients of the granted
       ability. Prompt once, then re-apply the effect so the selected_cards
       branch below registers per member. */
    const char *stage_members = rb_effect_extra(effect, "select_stage_members");
    int stage_member_targeting = stage_members && !strcmp(stage_members, "true");
    if (stage_member_targeting && g->n_selected_cards == 0) {
        const char *group = rb_effect_extra(effect, "group_names");
        if (group && *group) {
            int target_player = rb_resolve_target_player(
                g, effect->target ? effect->target : "self");
            if (target_player < 0 || target_player > 1) return 0;
            int candidate_positions[RB_STAGE_SIZE];
            int count = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++) {
                int cid = g->p[target_player].stage[i];
                if (cid != RB_EMPTY_SLOT && ae_group_matches_csv_any(cid, group)) {
                    candidate_positions[count] = i;
                    count++;
                }
            }
            if (count > 0) {
                /* ability_ops.rs:88 — `(effect.count_or(1) as usize).min(len)`.
                 * `count_or` supplies the default ONLY when the field is ABSENT
                 * (the C sentinel is -1), so a present 0 stays 0. */
                int pick = effect->count >= 0 ? effect->count : 1;
                if (pick > count) pick = count;
                rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage",
                               effect->card_type_field[0] ? effect->card_type_field : "member_card",
                               pick, 1, "gain_ability_targets");
                strncpy(g->queue.pending.filter_group, group,
                        sizeof(g->queue.pending.filter_group) - 1);
                g->queue.pending.n_filtered_indices = count;
                for (int i = 0; i < count; i++)
                    g->queue.pending.filtered_indices[i] = candidate_positions[i];
                strncpy(g->queue.pending.target_player_id,
                        effect->target ? effect->target : "self",
                        sizeof(g->queue.pending.target_player_id) - 1);
                rb_queue_pause_for_choice(g, &g->queue.pending);
                /* Re-apply this effect after the pick: generic SelectCard
                   resume publishes selected_cards and re-runs queue.deferred. */
                g->queue.resume_mode = RB_RESUME_DIRECT;
                g->queue.resume_eff = effect;
                g->queue.deferred = effect;
                g->queue.resume_actor = actor;
                g->queue.resume_host = host_cid;
                return 1;
            }
        }
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, targets, RB_MAX_RECENTLY_MOVED);
    if (!targets) return 0;
#else
    int targets[RB_MAX_RECENTLY_MOVED];
#endif
    int target_count = 0;
    const char *picker = rb_effect_extra(effect, "picker");
    if (picker && !strcmp(picker, "most_hearts") && g->n_selected_cards == 0) {
        /* ability_ops.rs:120-143 -- recipients are selected by a PROPERTY over
           both stages (strict maximum, a tie yields none), not by a zone or a
           count. The generic arms below bound the gain to the activating LIVE
           card, which is exactly the measured wrong answer (the gained 常時
           landed on the live twice and on no member). */
        target_count = rb_condition_most_hearts(g, targets, RB_MAX_RECENTLY_MOVED);
        if (target_count < 0) target_count = 0;
    } else if (g->n_selected_cards > 0) {
        for (int i = 0; i < g->n_selected_cards && target_count < RB_MAX_RECENTLY_MOVED; i++)
            targets[target_count++] = g->selected_cards[i];
    } else if (rb_effect_extra(effect, "anaphora") &&
               !strcmp(rb_effect_extra(effect, "anaphora"), "cost_waited") &&
               g->n_last_cost_waited_members > 0) {
        for (int i = 0; i < g->n_last_cost_waited_members && target_count < RB_MAX_RECENTLY_MOVED; i++)
            targets[target_count++] = g->last_cost_waited_members[i];
    } else {
        int activating = g->activating_card >= 0 ? g->activating_card : host_cid;
        if (activating >= 0) targets[target_count++] = activating;
    }

    const char *text = rb_effect_extra(effect, "ability_gain");
    if (!text || !*text) text = effect->text;
    if (!text) text = "";
    for (int i = 0; i < target_count; i++) {
        g->n_selected_cards = 1;
        g->selected_cards[0] = targets[i];
        AbilityEffect copy = *effect;
        copy.n_child = 0;
        copy.primary_effect = NULL;
        copy.alternative_effect = NULL;
        copy.look_action = NULL;
        copy.select_action = NULL;
        copy.followup_action = NULL;
        copy.optional_action = NULL;
        copy.conditional_action = NULL;
        rb_gain_ability(g, actor, &copy);
    }
    g->n_selected_cards = 0;
    translated_log(g, actor, "[[log_gain_ability]]");
    return target_count > 0;
}

static int enqueue_matching_ability(GameState *g, int actor, int card_id,
                                   const char *trigger)
{
    int count = rb_card_num_abilities((uint32_t)card_id);
    int queued = 0;
    for (int i = 0; i < count; i++) {
        Ability ability;
        if (!rb_decode_card_ability((uint32_t)card_id, i, &ability)) continue;
        int match = !trigger || !*trigger ||
                    (ability.triggers && strstr(ability.triggers, trigger));
        if (match) {
            /* Q273: fire through the normal ability queue so the ability's
               own cost is paid before its effect resolves. */
            int index = rb_queue_make_entry(g, card_id, i);
            if (index >= 0) {
                snprintf(g->queue.entries[index].player_id,
                         sizeof(g->queue.entries[index].player_id), "%s",
                         actor == 0 ? "p1" : "p2");
                rb_queue_set_entry_trigger(g, index, trigger, NULL, 0);
                queued++;
            }
        }
        rb_free_ability(&ability);
        if (queued) break;
    }
    return queued;
}

/* Rule 9.6.2.4.2: activating an ability resolves it through the normal play
   procedure (9.6.2), which executes the effect written on the played ability. */
int rb_translated_execute_activate_ability(GameState *g, int actor,
                                             AbilityEffect *effect, int host_cid)
{
    if (!g || !effect) return 0;
    const char *source_card = rb_effect_extra(effect, "source_card");
    const char *target_trigger = rb_effect_extra(effect, "target_trigger");
    /* ability_ops.rs:396-399 / :478-630 — 「その【登場】能力をコストを支払わずに
       発動させる」: fire the most recently gained <target_trigger> ability on
       the activating (gaining) member, marked cost_waived so its cost is
       skipped without setting cost_paid (Q345 / Q343 / Q342). */
    if (source_card && !strcmp(source_card, "self_gained")) {
        int gainer = g->activating_card;
        if (gainer < 0) return 0;
        int ng = rb_card_num_gained_abilities(g, gainer);
        int gidx = -1;
        for (int k = ng - 1; k >= 0; k--) {
            const Ability *ga = rb_card_gained_ability(g, gainer, k);
            if (ga && (!target_trigger || !*target_trigger ||
                       (ga->triggers && strstr(ga->triggers, target_trigger)))) {
                gidx = k; break;
            }
        }
        if (gidx < 0) return 0;
        int aidx = RB_GAINED_ABILITY_INDEX_BASE + gidx;
        int qidx = rb_queue_enqueue(g, gainer, aidx, aidx,
                                    actor == 0 ? "p1" : "p2", NULL);
        if (qidx < 0) return 0;
        g->queue.entries[qidx].cost_waived = 1;
        extern void rb_consume_gained_ability_triggers(GameState *g, int card_id, int gidx);
        rb_consume_gained_ability_triggers(g, gainer, gidx);
        translated_log(g, actor, "[[log_activated_ability]]");
        return 1;
    }
    if (!target_trigger || !*target_trigger) {
        int target = g->activating_card >= 0 ? g->activating_card : host_cid;
        if (target >= 0) {
            AbilityEffect copy = *effect;
            copy.text = effect->text ? effect->text : (char *)"";
            rb_gain_ability(g, actor, &copy);
        }
        return 1;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, selected, RB_MAX_RECENTLY_MOVED);
    if (!selected) return 0;
#else
    int selected[RB_MAX_RECENTLY_MOVED];
#endif
    int selected_count = 0;
    /* Rust (ability_effects.rs:153-165): only "previous_selected" fans out over
     * the selected cards and only "cost_card" contributes a single card; any
     * other source_card contributes NONE (the `_ => None` arm), so the trigger
     * branch below is entered with an empty card list and fires nothing. */
    if (source_card && !strcmp(source_card, "previous_selected")) {
        selected_count = g->n_selected_cards;
        if (selected_count > RB_MAX_RECENTLY_MOVED)
            selected_count = RB_MAX_RECENTLY_MOVED;
        memcpy(selected, g->selected_cards, sizeof(int) * (size_t)selected_count);
    } else if (source_card && !strcmp(source_card, "cost_card") &&
               g->n_recently_moved > 0) {
        selected[0] = g->recently_moved[g->n_recently_moved - 1];
        selected_count = 1;
    }

    int queued = 0;
    for (int i = 0; i < selected_count; i++)
        queued += enqueue_matching_ability(g, actor, selected[i], target_trigger);
    if (queued) {
        translated_log(g, actor, "[[log_activated_ability]]");
    }
    return queued > 0;
}

/* Rule 9.3.1-9.3.2: an effect may make an ability invalid; the invalidated
   part still exists as an ability but produces no effect. */
int rb_translated_execute_invalidate_ability(GameState *g, int actor,
                                              AbilityEffect *effect)
{
    if (!g || !effect) return 0;
    fprintf(stderr, "[DBG_INVAL] actor=%d act=%d tt=%s dur=%s tgt=%s ct=%s gn=%s self=%s n_sel=%d\n",
            actor, g->activating_card, rb_effect_extra(effect,"target_trigger")?:"-",
            rb_effect_extra(effect,"duration")?:"-", effect->target?effect->target:"-",
            effect->card_type_field,
            rb_effect_extra(effect,"group_names")?:"-",
            effect->self_target_field, g->n_selected_cards);
    const char *trigger = rb_effect_extra(effect, "target_trigger");
    if (!trigger || !*trigger) return 0;
    /* Rust (ability_effects.rs:242-251) runs the duration code through
     * util::parse_duration and REFUSES an unsupported one; an absent duration
     * code means Duration::Permanent. */
    const char *duration = rb_effect_extra(effect, "duration");
    if (duration && *duration && !rb_parse_duration(duration)) return 0;
    if (!duration || !*duration) duration = "permanent";
    const char *target = effect->target ? effect->target : "self";
    int target_player = rb_resolve_target_player(g, target);
    if (target_player < 0 || target_player > 1) target_player = actor;
    const char *card_type = effect->card_type_field[0]
                            ? effect->card_type_field
                            : rb_effect_extra(effect, "card_type");
    const char *group = rb_effect_extra(effect, "group_names");

    if (effect_is_self_target(effect)) {
        int card_id = g->activating_card;
        int ok = rb_try_add_ability_invalidation(g, card_id, trigger, duration);
        /* ability_ops.rs:662 last_action_result = Some((action, succeeded)) */
        g->queue.last_action_result = ok ? 1 : 2;
        return ok;
    }

    int candidates[RB_STAGE_SIZE];
    int positions[RB_STAGE_SIZE];
    int count = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        int card_id = g->p[target_player].stage[i];
        if (card_id == RB_EMPTY_SLOT) continue;
        if (card_type && !rb_card_matches_type(card_id, card_type)) continue;
        /* ability_ops.rs:310-311 `CardFilter::from_effect(effect)` +
           util.rs:2011 matching_ids -> CardFilter::check_group (util.rs:1484),
           which accepts the first entry OR any of the whole list. */
        if (group && !ae_group_matches_csv_any(card_id, group)) continue;
        /* ability_ops.rs:691-706: the prompt is over every matching member;
           trigger presence gates only the result. */
        candidates[count] = card_id;
        positions[count] = i;
        count++;
    }
    if (count == 0) { g->queue.last_action_result = 2; return 0; }
    int selected = -1;
    if (g->n_selected_cards > 0) {
        selected = g->selected_cards[0];
    } else {
        /* ability_ops.rs:723-757 -- ALWAYS prompt when a matching member
           exists (one candidate included). */
        int pick = effect->count > 0 ? effect->count : 1;
        if (pick > count) pick = count;
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage",
                       card_type ? card_type : "member_card", pick,
                       effect->is_optional, "invalidate_ability");
        g->queue.pending.n_filtered_indices = count;
        for (int i = 0; i < count; i++)
            g->queue.pending.filtered_indices[i] = positions[i];
        /* ability_ops.rs:357 `.group(effect.group_names_any().and_then(|g| g.first()
           .cloned()))` — ONE name, `group_names.first()`. Unlike the candidate
           scan above, this is the value stamped onto the Choice. */
        char grpbuf[128];
        const char *grp = ae_group_name_first(group, grpbuf, sizeof grpbuf);
        size_t glen = grp ? strlen(grp) : 0;
        if (glen >= sizeof(g->queue.pending.filter_group))
            glen = sizeof(g->queue.pending.filter_group) - 1;
        if (glen) memcpy(g->queue.pending.filter_group, grp, glen);
        g->queue.pending.filter_group[glen] = '\0';
        snprintf(g->queue.pending.target_player_id,
                 sizeof(g->queue.pending.target_player_id), "%s", target);
        rb_queue_pause_for_choice(g, &g->queue.pending);
        /* Re-apply this effect after the pick (generic SelectCard resume
           publishes the pick and re-runs queue.deferred). */
        g->queue.resume_mode = RB_RESUME_DIRECT;
        g->queue.resume_eff = effect;
        g->queue.deferred = effect;
        g->queue.resume_actor = actor;
        g->queue.resume_host = g->activating_card;
        return 1;
    }

    int success = 0;
    /* ability_ops.rs:759-766 -- succeeded = valid.contains(pick) &&
       try_add_ability_invalidation(..), where valid = matching members that
       HAVE the trigger and are not already invalidated (Q316: picking an
       already-invalidated member is allowed, it just invalidates nothing). */
    for (int i = 0; i < count; i++) {
        if (candidates[i] != selected) continue;
        if (!rb_card_has_ability_trigger_for(g, selected, trigger)) continue;
        if (rb_ability_is_invalidated(g, selected, trigger)) continue;
        success = rb_try_add_ability_invalidation(g, selected, trigger, duration);
    }
    g->n_selected_cards = 0;
    g->queue.last_action_result = success ? 1 : 2;
    return success;
}

/* Rule 9.7.2: a 自動能力 becomes 待機状態 when its 誘発条件 is satisfied;
   suppressing the trigger keeps it from reaching that step. */
int rb_translated_execute_suppress_ability_trigger(GameState *g, int actor,
                                                    AbilityEffect *effect)
{
    if (!g || !effect) return 0;
    const char *trigger = rb_effect_extra(effect, "suppressed_trigger");
    rb_suppress_ability_trigger(g, actor, effect, g->activating_card);
    char text[128];
    snprintf(text, sizeof(text), "[[log_suppress_ability:trigger=%s]]",
             trigger ? trigger : "unknown");
    translated_log(g, actor, text);
    return 1;
}

/* engine/src/core/card.rs:1808-1812 -- `filter_bool_getter!` expands to
 * `self.kind.as_deref()?.filter()?.all_regions`, i.e. `Option<bool>` taken
 * straight off the decoded filter field: an ABSENT all_regions is None, which
 * `unwrap_or(false)` at ability_ops.rs:156 turns into the single-region arm.
 * The C bytecode decoder flattens it into the generic extras table as a
 * string, so a present-but-false value must read as false rather than as
 * absent -- both spellings the decoder can produce. */
static int ae_all_regions_any(const AbilityEffect *effect)
{
    const char *v = rb_effect_extra(effect, "all_regions");
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

/* Rule 9.9.3: changing a card's identity is a 継続効果 that changes card
   information and applies as soon as the card is in the affected zone. */
int rb_translated_execute_set_card_identity_effect(GameState *g, int actor,
                                                    AbilityEffect *effect,
                                                    int host_cid)
{
    if (!g || !effect) return 0;
    /* ability_ops.rs:151-165: all_regions selects the per-identity
       prohibition spelling; otherwise the single joined entry. */
    if (ae_all_regions_any(effect))
        rb_effect_set_card_identity_all_regions(g, actor, effect, host_cid);
    else
        rb_effect_set_card_identity(g, actor, effect, host_cid);
    return 1;
}

static int trigger_filter_matches(const Ability *ability, const char *filter)
{
    if (!filter || !*filter) return 1;
    char buffer[256];
    snprintf(buffer, sizeof(buffer), "%s", filter);
    char *token = strtok(buffer, ",");
    while (token) {
        if (ability->triggers &&
            (strstr(ability->triggers, token) || strstr(token, ability->triggers))) {
            return 1;
        }
        token = strtok(NULL, ",");
    }
    return 0;
}

static int copy_source_ability(GameState *g, int target_card, const Ability *source)
{
    if (!g || !source) return 0;
    Ability copy;
    memset(&copy, 0, sizeof(copy));
    copy.full_text = rb_strdup2(source->full_text ? source->full_text : "");
    copy.triggerless_text = rb_strdup2(source->triggerless_text ? source->triggerless_text : "");
    copy.triggers = rb_strdup2(source->triggers ? source->triggers : "");
    copy.use_limit = source->use_limit;
    copy.is_null = source->is_null;
    copy.cost = source->cost ? rb_effect_deep_clone(source->cost) : NULL;
    copy.effect = source->effect ? rb_effect_deep_clone(source->effect) : NULL;
    int index = rb_register_gained_ability(g, target_card, &copy);
    if (index < 0) {
        rb_free_ability(&copy);
        return 0;
    }
    return 1;
}

/* ability_ops.rs:593-700 execute_gain_ability_from_source(gs, effect).
   Shared core: both the executor dispatch (below) and the constant scan in
   turn/triggers.c call this. The constant path must NOT recalculate constants
   (it is already inside rb_recalc_constants); the executor wrapper does. */
/* Rule 9.9.1.2: the abilities copied from under-cards are granted by a
   継続効果 and applied in the ability-grant layer of 9.9.1. */
int rb_ability_gain_from_source_core(GameState *g, int actor,
                                      AbilityEffect *effect, int host_cid)
{
    if (!g || !effect) return 0;
    int target_card = g->activating_card >= 0 ? g->activating_card : host_cid;
    if (target_card < 0) return 0;
    while (rb_card_num_gained_abilities(g, target_card) > 0)
        rb_remove_gained_ability(g, target_card, 0);

    int owner = rb_owner_of_card(g, target_card);
    if (owner < 0) owner = actor;
    int area = -1;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        if (g->p[owner].stage[i] == target_card) {
            area = i;
            break;
        }
    }
    if (area < 0) return 0;

    const char *card_type = effect->card_type_field[0]
                            ? effect->card_type_field
                            : rb_effect_extra(effect, "card_type");
    const char *cost_limit_text = rb_effect_extra(effect, "cost_limit");
    int cost_limit = cost_limit_text ? atoi(cost_limit_text) : -1;
    const char *cost_op = rb_effect_extra(effect, "cost_limit_operator");
    const char *group = rb_effect_extra(effect, "group_names");
    const char *trigger_filter = rb_effect_extra(effect, "trigger_filter");
    int copied = 0;
    RbBag *under = &g->p[owner].under_cards[area];
    for (int i = 0; i < under->n; i++) {
        int source_card = under->cards[i];
        if (source_card < 0) continue;
        if (card_type && !rb_card_matches_type(source_card, card_type)) continue;
        if (cost_limit >= 0 && !rb_card_matches_cost_limit(source_card, cost_limit, cost_op)) continue;
        if (group && !ae_group_matches_csv_any(source_card, group)) continue;
        int count = rb_card_num_abilities((uint32_t)source_card);
        for (int a = 0; a < count; a++) {
            Ability source;
            if (!rb_decode_card_ability((uint32_t)source_card, a, &source)) continue;
            if (trigger_filter_matches(&source, trigger_filter))
                copied += copy_source_ability(g, target_card, &source);
            rb_free_ability(&source);
        }
    }
    return copied;
}

/* dispatch.rs:169-171 executor wrapper: core plus the resolution tail
   (ability_ops.rs:702-707 rule log and :685-687 recalculate_constants). */
int rb_translated_execute_gain_ability_from_source(GameState *g, int actor,
                                                    AbilityEffect *effect,
                                                    int host_cid)
{
    int copied = rb_ability_gain_from_source_core(g, actor, effect, host_cid);
    if (copied) {
        char line[128];
        snprintf(line, sizeof(line), "[[log_gain_ability_from_source:%d]]", copied);
        translated_log(g, actor, line);
        rb_recalc_constants(g);
    }
    return copied > 0;
}
