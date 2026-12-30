/* ============================================================================
 * match_runner.c -- C twin of Rust's shared embedded match runner
 *                    (engine/src/game/match_runner.rs) on top of
 *                    game_setup::generate_possible_actions / execute_action.
 *
 * WHY THIS FILE EXISTS
 * The C engine can resolve a whole turn (rb_turn, src/engine.c) but it never
 * actually PLAYS: rb_turn deliberately passes the Main phase and the
 * live-card-set windows (engine.c:2037-2052 says so in its own words), so a
 * game loops on an empty board. Rust's embedded frontends do not use a turn
 * machine at all -- they drive the match decision by decision
 * (match_runner.rs:648-738 run_match_state):
 *
 *     loop {
 *         check_victory; if decided -> stop;
 *         settle_auto;
 *         if loop_detected -> stop;
 *         acts = generate_possible_actions();
 *         if acts empty -> advance_phase; reset_loop_detection; continue;
 *         if a prompt is pending -> answer it (AI or player);
 *         else                    -> take one action (AI or player);
 *         reset_loop_detection; settle_auto;
 *     }
 *
 * This file is that loop's C surface (include/match_runner.h). A console shell
 * renders rb_match_prompt / rb_match_options and sends input back through
 * rb_match_choose; the AI policy (rb_match_ai_step and friends) is the port of
 * match_runner.rs's ai_pick_action / ai_handle_choice / ai_turn.
 *
 * THE ROW CONTRACT (include/match_runner.h:29-53)
 * RbMatchOption carries the executable payload of Rust's ActionParameters:
 * action_type + card_id + card_indices + stage_area_index + use_baton_touch +
 * ability_index. Those are exactly the six fields execute_action reads
 * (game_setup.rs:681-693). rb_match_options fills every one of them from the
 * generator and rb_match_choose copies them into an RbSetupAction and calls
 * the ONE C dispatcher (game_setup.c:779 rb_setup_execute_action, the port of
 * game_setup.rs:674 execute_action) -- it never re-derives a field.
 *
 * WHAT IT SUPPORTS
 *   - The whole pre-game ceremony: rb_match_start builds both decks from
 *     card-record indices (Rust build_match_state, match_runner.rs:600-632),
 *     then the loop drives RPS -> ChooseFirstAttacker -> opening hands ->
 *     mulligans -> Active, exactly as the Rust host does through
 *     game_setup::execute_action (game_setup.rs:1838-1899, :1846-1857).
 *   - Every phase Rust's generate_possible_actions answers:
 *       RockPaperScissors       match_runner->game_setup.rs:916, :1838-1844
 *       ChooseFirstAttacker     game_setup.rs:917-919, :1846-1857
 *       Mulligan*               game_setup.rs:920-921, :1859-1899
 *       Main                    game_setup.rs:925, :2599-2652
 *       LiveCardSet*            game_setup.rs:926-929, :3074-3136
 *   - Pending choices of every RbChoiceKind the C has: SelectCard,
 *     SelectTarget, SelectHeartColor, SelectNumber, SelectPosition and
 *     SelectAutoAbility (which the C also uses for Rust's SelectLiveSuccess --
 *     src/ability/types.c:524-525). A pending prompt always overrides the phase
 *     list (game_setup.rs:911-913), and answers are derived from the prompt's
 *     own data (filtered_indices / heart_options / auto options / count),
 *     never a blind -1 (the failure engine.c:2046-2051 records).
 *
 * WHAT IT DOES NOT (all deliberate, each for a stated reason)
 *   - No non-baton play into an occupied area (game_setup.rs:2483-2533):
 *     Player::is_area_locked has no C twin (0 hits tree-wide), so offering it
 *     could offer an illegal play. Baton touch is still offered.
 *     (Rust cites Q336 there: the arriver lands first, then the old occupant
 *     goes to the waitroom -- no transient empty-slot window.)
 *   - No 3DS/link transport (match_runner.rs:386-387, :418-460): offline loop
 *     only, which is all a single-process console shell needs.
 *   - No per-action observation history (game_setup.rs:743-770): the C has no
 *     observation ring (rb_setup_execute_action's own header notes the same).
 * ==========================================================================*/

#include "match_runner.h"
#include "deck_builder.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* -- Functions that exist in the C port but are not declared in rabuka.h --
 * (the same local-extern pattern src/turn/phase.c uses for the rb_setup_*
 * family; include/rabuka.h is not this task's to edit). -- */
int  rb_setup_execute_action(GameState *g, const RbSetupAction *a);
int  rb_setup_is_automatic_phase(const GameState *g);
void rb_setup_reset_loop_detection(GameState *g);
int  rb_setup_mulligan_owner_index(const GameState *g);
int  rb_setup_mulligan_candidates(const GameState *g, RbSetupHandCandidate *out, int max);
int  rb_setup_live_card_candidates(const GameState *g, RbSetupHandCandidate *out, int max);
int  rb_setup_play_candidates(const GameState *g, RbSetupPlayCandidate *out, int max);
int  rb_setup_ability_candidates(const GameState *g, RbSetupAbilityCandidate *out, int max);
/* ability/util.c owns it; rabuka.h does not export it (same pattern as the
   setup_* helpers above). Resolves a named zone to card ids, used only to put
   real card numbers in menu labels. */
int  rb_zone_card_ids(const GameState *g, int pl, const char *zone, int *out_ids, int max);

/* -- Debug channel --
 * Permanent [TAG] diagnostics behind an env var (translation brief rule 6):
 * they cost nothing when RB_MATCH_DEBUG is unset and make the next debugging
 * session a file read. */
#define MATCH_DEBUG(...)                                  \
    do {                                                  \
        if (rb_debug_enabled("RB_MATCH_DEBUG"))            \
            fprintf(stderr, "[MATCH] " __VA_ARGS__);       \
    } while (0)

/* Live-set toggle state, index-aligned with the last rb_match_options list.
 * RbMatchOption has no `selected` field (include/match_runner.h:36-53), but
 * Rust's ai_pick_action reads it to prefer UNSELECTED live rows
 * (match_runner.rs:253-263); the label carries it for a shell and this side
 * table carries it for the AI. Execution never reads it -- the row's own
 * payload is complete. */
static int s_row_selected[RB_MATCH_MAX_OPTIONS];

/* -- Small helpers --*/

/* The engine's spelling of "the game is still running" (rb_game_init seeds
 * winner = -1; every terminal path sets it -- the same test
 * rb_setup_is_automatic_phase's caller uses, game_setup.c:309-311). */
static int match_ongoing(const GameState *g) {
    return g && g->winner == -1 && g->phase != RB_PHASE_DONE;
}

/* A stable fingerprint of everything the runner can change. Used ONLY to
 * bound "no progress" repeats in rb_match_run_ai; the engine's own loop
 * detection (rb_is_loop_detected / rb_check_permanent_loop) is the faithful
 * one and is consulted first in every step (match_runner.rs:665-668). */
static uint64_t match_progress_signature(const GameState *g) {
    uint64_t h = 1469598103934665603ull;   /* FNV-1a offset basis */
#define MATCH_MIX(v) do { h ^= (uint64_t)(v); h *= 1099511628211ull; } while (0)
    MATCH_MIX(g->turn);
    MATCH_MIX(g->phase);
    MATCH_MIX(g->active);
    MATCH_MIX(g->winner);
    MATCH_MIX(g->queue.n_entries);
    MATCH_MIX(g->queue.has_pending);
    MATCH_MIX(g->queue.pending.kind);
    MATCH_MIX(g->queue.pending.count);
    MATCH_MIX(g->n_selected_cards);
    for (int pl = 0; pl < 2; pl++) {
        MATCH_MIX(g->p[pl].hand.n);
        MATCH_MIX(g->p[pl].score);
        MATCH_MIX(g->p[pl].success.n);
        MATCH_MIX(g->p[pl].live.n);
        MATCH_MIX(g->p[pl].energy_active);
        for (int s = 0; s < RB_STAGE_SIZE; s++)
            MATCH_MIX(g->p[pl].stage[s] + 2);
    }
#undef MATCH_MIX
    return h;
}

/* Menu labels are UI-only: the AI policy (match_ai_pick_action) reads kind,
 * action_type and the payload, never `label`. Building a label costs a card
 * decode (match_card_label), and the AI rebuilds the row list thousands of
 * times per turn -- on a 200 MHz SH-4 that is the bulk of "AI THINKING". So
 * label generation is an explicit property of the call: the shell's
 * rb_match_options keeps every label, the AI path skips them. Row ORDER and
 * payload never depend on it. Declared before match_card_label, which reads
 * it. */
static int s_options_without_labels;

/* Optional caller-provided scratch buffer (e.g. static .bss opts[] in
 * console_shell.c) so rb_match_ai_step / rb_match_choose never place
 * RbMatchOption[RB_MATCH_MAX_OPTIONS] on the stack. */
static RbMatchOption *s_scratch_opts;
static int s_scratch_cap;

void rb_match_set_scratch(RbMatchOption *buf, int cap) {
    s_scratch_opts = (buf && cap > 0) ? buf : NULL;
    s_scratch_cap = (buf && cap > 0) ? cap : 0;
}

/* Menu label for a card option. Consoles without a Japanese font (Dreamcast)
 * show the ASCII card number; the Saturn port has a subsetted UTF-8 VDP2 font
 * (SATURN_JA_NAMES), so it shows the Japanese card NAME instead. Falls back to
 * the card number, then "#id". AI path skips label generation entirely. */
static void match_card_label(int card_id, char *out, size_t cap) {
    if (cap) out[0] = '\0';
    if (s_options_without_labels) return;   /* AI path: labels are never read */
    Card card;
    memset(&card, 0, sizeof(card));
    if (card_id >= 0 && rb_card_get_card_by_id(card_id, &card)) {
#ifdef SATURN_JA_NAMES
        const char *nm = card.name;
        if (nm && nm[0]) snprintf(out, cap, "%s", nm);
        else {
            const char *no = rb_card_string(card.card_no_idx);
            if (no && no[0]) snprintf(out, cap, "%s", no);
            else            snprintf(out, cap, "#%d", card_id);
        }
#else
        const char *no = rb_card_string(card.card_no_idx);
        if (no && no[0]) snprintf(out, cap, "%s", no);
        else            snprintf(out, cap, "#%d", card_id);
#endif
        rb_free_card(&card);
        return;
    }
    snprintf(out, cap, "#%d", card_id);
}

static const char *match_area_name(int area) {
    switch (area) {
        case 0: return "L";
        case 1: return "C";
        case 2: return "R";
        default: return "?";
    }
}

/* -- Row sink --
 * The single place an RbMatchOption is created, so the payload fields can
 * never be half-filled by one builder and forgotten by another. */
typedef struct {
    RbMatchOption *out;
    int max;
    int n;
} MatchRows;

static RbMatchOption *match_new_row(MatchRows *r) {
    if (!r || r->n >= r->max || r->n >= RB_MATCH_MAX_OPTIONS) return NULL;
    RbMatchOption *row = &r->out[r->n];
    memset(row, 0, sizeof(*row));
    row->card_id = -1;
    row->stage_area_index = -1;
    row->use_baton_touch = -1;
    row->ability_index = -1;
    s_row_selected[r->n] = 0;
    r->n++;
    return row;
}

/* A phase action row: the payload IS the action (game_setup.rs:272-286). */
static int match_add_phase(MatchRows *r, int action_type, const char *label) {
    RbMatchOption *row = match_new_row(r);
    if (!row) return 0;
    row->kind = 0;
    row->action_type = action_type;
    snprintf(row->label, sizeof(row->label), "%s", label ? label : "");
    return 1;
}

/* A prompt-answer row: value is the answer the engine takes, delivered on the
 * card_id channel (single) or the card_indices channel (multi), exactly the
 * two channels Rust's resume_with_choice has (turn/actions/mod.rs:822,
 * build_choice_result :1305-1574). */
static int match_add_answer(MatchRows *r, int action_type, int value,
                            const int *indices, int n_indices, const char *label) {
    RbMatchOption *row = match_new_row(r);
    if (!row) return 0;
    row->kind = 1;
    row->action_type = action_type;
    row->value = value;
    row->has_card_id = 1;
    row->card_id = value;
    if (indices && n_indices > 0) {
        if (n_indices > RB_MATCH_MAX_INDICES) n_indices = RB_MATCH_MAX_INDICES;
        for (int i = 0; i < n_indices; i++) row->card_indices[i] = indices[i];
        row->n_card_indices = n_indices;
        row->multi = n_indices > 1;
    }
    snprintf(row->label, sizeof(row->label), "%s", label ? label : "");
    return 1;
}

/* The skip/decline row. Rust encodes a skip as an empty answer
 * (ChoiceResult::Skip); the C dispatcher spells "no single index" as
 * card_id = -1 (game_setup.c:803-808), which the resume path reads as
 * was_skip (src/ability/choice/choice_resume.c). */
static int match_add_skip(MatchRows *r, const char *label) {
    RbMatchOption *row = match_new_row(r);
    if (!row) return 0;
    row->kind = 2;
    row->action_type = RB_SETUP_ACT_CHOICE_SKIP;
    row->value = -1;
    row->has_card_id = 1;
    row->card_id = -1;
    snprintf(row->label, sizeof(row->label), "%s", label ? label : "Skip");
    return 1;
}

/* -- Choice metadata: how many legal answers does a prompt offer? --
 * These mirror the offer-generation half of game_setup.rs so the AI and the
 * menu only ever name an answer the engine accepts. */

/* game_setup.rs:1087-1244 select_card_candidates, count only: resolve the
 * requesting seat, then count the cards of the named zone. */
/* Resolve the seat whose zone a SelectCard prompt offers, matching the answer
 * path (rb_resolver_handle_select_card). The prompt's target_player_id is
 * authoritative when it names a seat ("p1"/"p2") or a relative target
 * ("self"/"opponent"); when it is empty (the common shape for a debut/activation
 * hand select), the prompt's own answerer (`Choice.actor`) answers, and the
 * ability master is the last fallback. Using pl=0 here made every p2-driven
 * select display p1's hand cards (and "#-1" for ordinals past p1's hand), so
 * the player could not see what they were picking.
   rb_resolve_master_id is declared in include/rabuka_internal.h. */

static int match_select_card_seat(const GameState *g, const RbChoice *ch) {
    if (ch->target_player_id && ch->target_player_id[0] == 'p' &&
        (ch->target_player_id[1] == '1' || ch->target_player_id[1] == '2'))
        return ch->target_player_id[1] - '1';
    if (ch->target_player_id && (ch->target_player_id[0] == 's' || ch->target_player_id[0] == 'o'))
        return rb_resolve_target_player(g, ch->target_player_id);
    if (ch->actor == 0 || ch->actor == 1)
        return ch->actor;
    if (g) {
        int master = rb_resolve_master_id(g);
        if (master >= 0) return master;
    }
    return 0;
}

static int match_select_card_candidate_count(const GameState *g, const RbChoice *ch) {
    if (!g || !ch) return 0;
    if (ch->filtered_indices.n > 0) return ch->filtered_indices.n;
    int seat = -1;
    if (ch->target_player_id && ch->target_player_id[0]) seat = rb_resolve_target_player(g, ch->target_player_id);
    if (seat < 0) seat = g->active;
    if (seat < 0 || seat > 1) return 0;
    const char *zone = (ch->zone && ch->zone[0]) ? ch->zone : "hand";
    if (rb_core_zone_is(zone, RB_CORE_ZONE_LOOKED_AT)) {
        int ids[RB_MAX_ZONE];
        return rb_looked_at_pool(g, seat, ids, RB_MAX_ZONE);
    }
    if (rb_core_zone_is(zone, RB_CORE_ZONE_UNDER_MEMBER)) {
        int n = 0;
        for (int s = 0; s < RB_STAGE_SIZE; s++) n += g->p[seat].under_cards[s].n;
        return n;
    }
    int ids[RB_MAX_ZONE];
    return rb_zone_cards(g, seat, zone, ids, RB_MAX_ZONE);
}

/* Number of legal answers for a SelectTarget prompt.
 * Rust match_runner.rs:140-156 reads `options.len().unwrap_or(2).max(1)`; the
 * C stores option lists in heart_options / characters, and position prompts
 * carry their candidate list in filtered_indices. */
static int match_target_option_count(const GameState *g, const RbChoice *ch) {
    if (!g || !ch) return 0;
    /* ConditionalChoice::Effects (RB_ROUTE_CONDITIONAL_CHOICE, e.g. the
     * LL-PR-004-PR live_start "what do you like?" question) stores its answer
     * effects in g->queue.choice_options[0..choice_options_n]. Rust's
     * Choice::SelectTarget carries `options: Some(vec![...])` whose len() is
     * the real answer count; the C mirror is choice_options_n. Without this,
     * a 3-answer choice fell through to the 2-item yes/no fallback, so only
     * options 0 and 1 were offered/answered and option 2 was unreachable. */
    int n_choice_opts = rb_resolver_choice_options_count(g);
    if (n_choice_opts > 0 &&
        (ch->route == RB_ROUTE_CONDITIONAL_CHOICE ||
         (ch->target && ch->target[0] && !strcmp(ch->target, "choice"))))
        return n_choice_opts;
    if (ch->target && ch->target[0] && !strcmp(ch->target, "choice_string"))
        return ch->count >= 0 ? ch->count + 1 : 1;
    if (ch->filtered_indices.n > 0) return ch->filtered_indices.n;
    if (ch->target && ch->target[0] && !strcmp(ch->target, "order")) {
        int ids[RB_MAX_ZONE];
        int seat = g->queue.pending.look_owner;
        if (seat < 0 || seat > 1) seat = g->active;
        int n = rb_looked_at_pool(g, seat, ids, RB_MAX_ZONE);
        if (n > 0) return n;
    }
    if (ch->heart_options.n > 0) return ch->heart_options.n;
    if (ch->characters.n > 0) return ch->characters.n;
    /* Rust's `.unwrap_or(2)`: no option list means the classic yes/no pair
     * (self_or_opponent, pay/skip, draw:skip ...). */
    return 2;
}

/* The number of answers a prompt offers. Rust's Choice enum carries its own
 * option vectors; the C keeps them in the prompt fields. */
static int match_choice_option_count(const GameState *g, const RbChoice *ch) {
    if (!g || !ch) return 0;
    switch (ch->kind) {
        case RB_CHOICE_SELECT_CARD:
            return match_select_card_candidate_count(g, ch);
        case RB_CHOICE_SELECT_TARGET:
            return match_target_option_count(g, ch);
        case RB_CHOICE_SELECT_HEART_COLOR:
            return ch->heart_options.n > 0 ? ch->heart_options.n : 1;
        case RB_CHOICE_SELECT_POSITION:
            return ch->filtered_indices.n > 0 ? ch->filtered_indices.n : RB_STAGE_SIZE;
        case RB_CHOICE_SELECT_AUTO_ABILITY:
            /* Two producers share this kind (rabuka.h:1077-1079): the Rule 9.5.3
             * ordering list (auto_option_queue_index.n options) and the Rule 8.4.7
             * live-success list (auto_option_queue_index.n == 0, answered with a
             * live-zone index). */
            if (ch->auto_option_queue_index.n > 0) return ch->auto_option_queue_index.n;
            return 1;
        default:
            return 0;
    }
}

/* -- Phase option builders --*/

/* RockPaperScissors -- game_setup.rs:1838-1844 generate_rps_actions. */
static void match_rps_options(MatchRows *r) {
    match_add_phase(r, RB_SETUP_ACT_ROCK_CHOICE, "Rock");
    match_add_phase(r, RB_SETUP_ACT_PAPER_CHOICE, "Paper");
    match_add_phase(r, RB_SETUP_ACT_SCISSORS_CHOICE, "Scissors");
}

/* ChooseFirstAttacker -- game_setup.rs:1846-1857
 * generate_choose_first_attacker_actions. */
static void match_choose_attacker_options(MatchRows *r) {
    match_add_phase(r, RB_SETUP_ACT_CHOOSE_FIRST_ATTACKER, "Go first");
    match_add_phase(r, RB_SETUP_ACT_CHOOSE_SECOND_ATTACKER, "Go second");
}

/* Mulligan -- game_setup.rs:1859-1899 generate_mulligan_actions: a
 * ConfirmMulligan header then one SelectMulligan row per hand card of the
 * mulligan OWNER (rb_setup_mulligan_owner_index is the C twin of
 * game_state/mod.rs:788-794). The per-card rows are what the AI must NOT
 * toggle forever -- match_runner.rs:240-250/295-298. */
static void match_mulligan_options(const GameState *g, MatchRows *r) {
    int owner = rb_setup_mulligan_owner_index(g);
    char label[96];
    snprintf(label, sizeof(label), "Confirm mulligan (P%d)", owner >= 0 ? owner + 1 : 1);
    match_add_phase(r, RB_SETUP_ACT_CONFIRM_MULLIGAN, label);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbSetupHandCandidate, rows, RB_MAX_HAND);
    if (!rows) return;
#else
    RbSetupHandCandidate rows[RB_MAX_HAND];
#endif
    int n = rb_setup_mulligan_candidates(g, rows, RB_MAX_HAND);
    for (int i = 0; i < n; i++) {
        char no[48];
        match_card_label(rows[i].card_id, no, sizeof(no));
        snprintf(label, sizeof(label), "%s hand[%d] %s",
                 rows[i].selected ? "[x]" : "[ ]", rows[i].hand_index, no);
        RbMatchOption *row = match_new_row(r);
        if (!row) break;
        row->kind = 0;
        row->action_type = RB_SETUP_ACT_SELECT_MULLIGAN;
        row->has_card_id = 1;
        row->card_id = rows[i].card_id;
        row->card_indices[0] = rows[i].hand_index;
        row->n_card_indices = 1;
        s_row_selected[r->n - 1] = rows[i].selected;
        snprintf(row->label, sizeof(row->label), "%s", label);
    }
}

/* Live card set -- game_setup.rs:3074-3136 generate_live_card_set_actions:
 * a ConfirmLiveCardSet header then one SelectLiveCard row per hand card, rows
 * past the limit withheld by rb_setup_live_card_candidates itself. */
/* Rule 8.2.2 / 8.2.4: each player picks up to 3 hand cards, places them face
 * down in the live card zone and draws as many -- the first player at 8.2.2,
 * the second player at 8.2.4. */
static void match_live_set_options(const GameState *g, MatchRows *r) {
    char label[96];
    snprintf(label, sizeof(label), "Confirm live set (P%d)", g->active + 1);
    match_add_phase(r, RB_SETUP_ACT_CONFIRM_LIVE_CARD_SET, label);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(RbSetupHandCandidate, rows, RB_MAX_HAND);
    if (!rows) return;
#else
    RbSetupHandCandidate rows[RB_MAX_HAND];
#endif
    int n = rb_setup_live_card_candidates(g, rows, RB_MAX_HAND);
    for (int i = 0; i < n; i++) {
        char no[48];
        match_card_label(rows[i].card_id, no, sizeof(no));
        snprintf(label, sizeof(label), "%s hand[%d] %s",
                 rows[i].selected ? "[x]" : "[ ]", rows[i].hand_index, no);
        RbMatchOption *row = match_new_row(r);
        if (!row) break;
        row->kind = 0;
        row->action_type = RB_SETUP_ACT_SELECT_LIVE_CARD;
        row->has_card_id = 1;
        row->card_id = rows[i].card_id;
        row->card_indices[0] = rows[i].hand_index;
        row->n_card_indices = 1;
        s_row_selected[r->n - 1] = rows[i].selected;
        snprintf(row->label, sizeof(row->label), "%s", label);
    }
}

/* Main phase -- game_setup.rs:2599-2652 generate_main_phase_actions.
 * Order is Rust's: Pass first (:2616-2619), the hand-play scan (:2637-2639,
 * gated on the play_member prohibition), then the stage activation scan and
 * the discard activation scan (:2644-2647).
 *
 * The per-card decision content comes from the C ports of those scans
 * (game_setup.c: rb_setup_play_candidates :1047, rb_setup_ability_candidates
 * :1223), which is exactly the "the rules stay on one side" split phase.c
 * already documents. */
/* Rule 7.7.2: the main phase gives the turn player a play timing -- activate
 * one ability of their cards (7.7.2.1) or play one member card from hand
 * (7.7.2.2); the Pass row declines the timing. */
static void match_main_options(const GameState *g, MatchRows *r) {
    match_add_phase(r, RB_SETUP_ACT_PASS, "Pass - end main phase");

    /* Emit stage/discard Ability activations BEFORE hand Play rows so they are
       always visible on Page 1 and can never be crowded out when a large hand
       fills RB_MATCH_MAX_OPTIONS. */
    int offer_cap = r->max - r->n;
    if (offer_cap > RB_MAX_HAND * RB_STAGE_SIZE) offer_cap = RB_MAX_HAND * RB_STAGE_SIZE;
    if (offer_cap > 0) {
        RbSetupAbilityCandidate *offers = (RbSetupAbilityCandidate *)malloc((size_t)offer_cap * sizeof(*offers));
        if (offers) {
            int n_offers = rb_setup_ability_candidates(g, offers, offer_cap);
            for (int i = 0; i < n_offers; i++) {
                RbMatchOption *out = match_new_row(r);
                if (!out) { free(offers); return; }
                out->kind = 0;
                out->action_type = RB_SETUP_ACT_USE_ABILITY;
                out->has_card_id = 1;
                out->card_id = offers[i].card_id;
                out->has_ability_index = 1;
                out->ability_index = offers[i].ability_index;
                if (!s_options_without_labels) {
                    char no[48];
                    match_card_label(offers[i].card_id, no, sizeof(no));
                    snprintf(out->label, sizeof(out->label), "Ability %s#%d (%s, E%d)", no,
                             offers[i].ability_index, offers[i].from_stage ? "stage" : "discard",
                             offers[i].effective_cost);
                }
            }
            free(offers);
        }
    }

    int hand_n = (g->active == 0 || g->active == 1) ? g->p[g->active].hand.n : 0;
    if (hand_n > RB_MAX_HAND) hand_n = RB_MAX_HAND;
    if (hand_n > 0 && r->n < r->max) {
        RbSetupPlayCandidate *plays = (RbSetupPlayCandidate *)malloc((size_t)hand_n * sizeof(*plays));
        if (plays) {
            int n_plays = rb_setup_play_candidates(g, plays, hand_n);
            for (int i = 0; i < n_plays; i++) {
                const RbSetupPlayCandidate *row = &plays[i];
                if (!row->any_area_available) continue;
                char no[48];
                if (!s_options_without_labels)
                    match_card_label(row->card_id, no, sizeof(no));
                for (int area = 0; area < RB_STAGE_SIZE; area++) {
                    if (!row->areas[area].available) continue;
                    RbMatchOption *out = match_new_row(r);
                    if (!out) { free(plays); return; }
                    out->kind = 0;
                    out->action_type = RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE;
                    out->has_card_id = 1;
                    out->card_id = row->card_id;
                    out->has_stage_area = 1;
                    out->stage_area_index = area;
                    out->use_baton_touch = row->areas[area].is_baton_touch ? 1 : 0;
                    if (!s_options_without_labels)
                        snprintf(out->label, sizeof(out->label), "Play %s -> %s (E%d%s)", no,
                                 match_area_name(area), row->areas[area].cost,
                                 row->areas[area].is_baton_touch ? " baton" : "");
                }
                for (int p = 0; p < row->n_pairs; p++) {
                    const RbSetupDoubleBatonOption *pair = &row->pairs[p];
                    RbMatchOption *out = match_new_row(r);
                    if (!out) { free(plays); return; }
                    out->kind = 0;
                    out->action_type = RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE;
                    out->has_card_id = 1;
                    out->card_id = row->card_id;
                    out->card_indices[0] = pair->area_index[0];
                    out->card_indices[1] = pair->area_index[1];
                    out->n_card_indices = 2;
                    out->has_stage_area = 1;
                    out->stage_area_index = pair->placement_area;
                    out->use_baton_touch = -1;
                    if (!s_options_without_labels)
                        snprintf(out->label, sizeof(out->label), "Play %s (%s+%s -> %s, E%d)", no,
                                 match_area_name(pair->area_index[0]),
                                 match_area_name(pair->area_index[1]),
                                 match_area_name(pair->placement_area), pair->cost);
                }
            }
            free(plays);
        }
    }
}

/* -- Pending-choice rows --
 * game_setup.rs:1246-1836 generate_pending_choice_actions. The rows carry the
 * answer on the two resume channels; the engine's own handler maps them (see
 * CHOICE_RENDERING.md section "Answer encoding summary").
 *
 * LABELS ARE UI-ONLY. Every row's answer value / indices are unchanged from the
 * original contract -- the AI policy and the engine's answer path never read a
 * label, so enriching the text cannot shift gameplay parity by one bit. The
 * whole label layer short-circuits on `s_options_without_labels`, which
 * rb_match_choose sets on every AI step. */

/* Rust game_setup.rs:664 last_number: the last run of ASCII digits, not just
 * the last digit ("Draw up to 10 cards" -> 10, not 0). */
static int match_last_number(const char *s, int defval) {
    if (!s || !*s) return defval;
    size_t len = strlen(s);
    size_t end = len;
    while (end > 0 && (s[end - 1] < '0' || s[end - 1] > '9')) end--;
    if (end == 0) return defval;
    size_t start = end;
    while (start > 0 && s[start - 1] >= '0' && s[start - 1] <= '9') start--;
    long v = strtol(s + start, NULL, 10);
    return v > 0 && v < 100000 ? (int)v : defval;
}

/* Copy printable ASCII from `src` into `out`, expanding `{{icon.png|Label}}`
 * markup to its display text (the part after '|') and replacing non-ASCII
 * bytes with '?'. Console BIOS fonts are ASCII-only; ability descriptions
 * from rb_desc_effect_en can contain icon markup or UTF-8 punctuation. */
static void match_ascii_label(const char *src, char *out, size_t cap) {
    if (!cap) return;
    out[0] = '\0';
    if (!src) return;
    size_t used = 0;
    const unsigned char *p = (const unsigned char *)src;
    while (*p && used + 1 < cap) {
        if (p[0] == '{' && p[1] == '{') {
            const unsigned char *bar = (const unsigned char *)strchr((const char *)p, '|');
            const unsigned char *close = (const unsigned char *)strstr((const char *)p, "}}");
            if (bar && close && bar < close) {
                p = bar + 1;
                continue;   /* emit the display text up to }} */
            }
            if (close) { p = close + 2; continue; }
        }
        if (p[0] == '}' && p[1] == '}') { p += 2; continue; }
        unsigned char c = p[0];
        if (c >= 32 && c < 127) {
            out[used++] = (char)c;
        } else if (c >= 0x80) {
            out[used++] = '?';
        }
        p++;
    }
    out[used] = '\0';
}

/* Extract the idx-th " / "-delimited option of a bilingual choice description
 * (game_setup.rs:1450-1500 Choice rendering), trimming outer spaces. */
static int match_split_delim(const char *s, const char *sep, int idx,
                             char *out, size_t cap) {
    if (!s || !*s || !sep || !*sep || !out || !cap || idx < 0) return 0;
    size_t slen = strlen(sep);
    const char *p = s;
    for (int i = 0; ; i++) {
        const char *hit = strstr(p, sep);
        size_t len = hit ? (size_t)(hit - p) : strlen(p);
        if (i == idx) {
            while (len > 0 && (*p == ' ' || *p == '\t')) { p++; len--; }
            while (len > 0 && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
            if (!len || len >= cap) return 0;
            memcpy(out, p, len);
            out[len] = '\0';
            return 1;
        }
        if (!hit) return 0;
        p = hit + slen;
    }
}

static const char *match_area_full(int area) {
    switch (area) {
        case 0: return "Left";
        case 1: return "Center";
        case 2: return "Right";
        default: return "?";
    }
}

/* Rich label for one SelectTarget option, mirroring Rust's
 * game_setup.rs:1250-1560. Returns 1 when it produced a descriptive label;
 * 0 lets the caller fall back to its own (heart_options / characters) text. */
static int match_target_label(const GameState *g, const RbChoice *ch, int stk,
                              int i, int n_opts, char *out, size_t cap) {
    if (s_options_without_labels || !ch || !out || !cap) return 0;
    const char *prompt = (ch->description_en && ch->description_en[0])
                             ? ch->description_en : rb_cstr(ch->description);
    char part[96];
    int pay_gate = (stk == RB_STK_PAY_OPTIONAL_COST_SKIP_OPTIONAL_COST ||
                    ch->route == RB_ROUTE_OPTIONAL_COST);

    if (pay_gate) {
        if (i == 0) {
            /* game_setup.rs:1258-1290: the pay row carries the gate's own
               description ("Pay optional cost"), the skip row declines it. */
            if (prompt[0] && !strstr(prompt, " / ") && strlen(prompt) + 1 <= cap)
                snprintf(out, cap, "%s", prompt);
            else
                snprintf(out, cap, "Yes (pay)");
            return 1;
        }
        return 0;
    }
    if (stk == RB_STK_PAY_COST_ALL_DISCARD) {
        if (i == 0) {
            snprintf(out, cap, "%.*s", (int)(cap - 1),
                     prompt[0] ? prompt : "Discard all hand");
            return 1;
        }
        return 0;
    }
    if (stk == RB_STK_CHOICE) {
        /* ConditionalChoice::Effects (the common shape): the queue's parked
           option effects carry the exact English description Rust's
           act.display_desc_for(lang) / menu_select_detailed renders. This is
           what turns the bare "Option 0" / "Option 1" pair into real choices. */
        if (g && i < rb_resolver_choice_options_count(g) &&
            rb_resolver_choice_option(g, i)) {
            AbilityEffect *opt = (AbilityEffect *)rb_resolver_choice_option(g, i);
            char *en = rb_desc_effect_en(opt);
            const char *src = (en && en[0]) ? en : opt->text;
            if (src && src[0]) {
                match_ascii_label(src, out, cap);
                if (out[0]) { rb_desc_free(en); return 1; }
            }
            rb_desc_free(en);
        }
        /* The bilingual " / "-split shape (game_setup.rs:1450-1500) and
           rules.c:1889's joined answers string. */
        if (match_split_delim(prompt, " / ", i, part, sizeof part)) {
            snprintf(out, cap, "%s", part);
            return 1;
        }
        return 0;
    }
    if (stk == RB_STK_CHOICE_STRING) {
        /* rules.c:1916 builds "Choose one: A, B, C"; invert it here. */
        if (match_split_delim(prompt, ", ", i, part, sizeof part)) {
            if (i == 0) {
                const char *colon = strchr(part, ':');
                if (colon) {
                    const char *q = colon + 1;
                    while (*q == ' ') q++;
                    if (*q) snprintf(out, cap, "%s", q);
                    else return 0;
                    return 1;
                }
            }
            snprintf(out, cap, "%s", part);
            return 1;
        }
        return 0;
    }
    if (stk == RB_STK_PRIMARY_ALTERNATIVE) {
        snprintf(out, cap, "%s: %s", i == 0 ? "Primary" : "Alternative",
                 prompt[0] ? prompt : (i == 0 ? "effect" : "effect"));
        return 1;
    }
    if (stk == RB_STK_APPLY_REPLACEMENT) {
        snprintf(out, cap, "%s", i == 0 ? "Apply replacement" : "Don't apply");
        return 1;
    }
    if (stk == RB_STK_DRAW_ANY_NUMBER) {
        int max_n = match_last_number(prompt, 5);
        int n = i <= max_n ? i : 0;
        snprintf(out, cap, n == 0 ? "Draw 0 (skip)" : "Draw %d", n);
        return 1;
    }
    if (stk == RB_STK_ORDER) {
        snprintf(out, cap, "Move card %d to top", i + 1);
        return 1;
    }
    if (stk == RB_STK_POSITION_DESTINATION ||
        (ch->target && !strcmp(ch->target, "area_select")) ||
        (ch->target && !strcmp(ch->target, "position_change"))) {
        /* game_setup.rs:1315-1401: bare area name or "Source -> Target". */
        const char *from = NULL;
        const char *at = strstr(prompt, "currently at ");
        if (at) {
            match_split_delim(at + 13, ")", 0, part, sizeof part);
            if (part[0]) from = part;
        }
        const char *to = match_area_full(ch->filtered_indices.n > i
                                         ? ch->filtered_indices.v[i] : i);
        if (from && strcmp(from, "Choose which member to move"))
            snprintf(out, cap, "%.40s -> %s", from, to);
        else
            snprintf(out, cap, "Move to %s", to);
        return 1;
    }
    if ((stk == RB_STK_CHOOSE_REQUIRED_HEARTS || stk == RB_STK_HEART_COLOR ||
         ch->kind == RB_CHOICE_SELECT_HEART_COLOR) && i < ch->heart_options.n) {
        snprintf(out, cap, "%s", rb_cstr(ch->heart_options.v[i]));
        return 1;
    }
    if (n_opts == 2) {
        /* Rust's yes_no_pair / make_choice_pair fallback. */
        snprintf(out, cap, "%s", i == 0 ? "Yes" : "No");
        return 1;
    }
    return 0;
}

static void match_choice_options(const GameState *g, const RbChoice *ch, MatchRows *r) {
    char label[96];
    int n_opts = match_choice_option_count(g, ch);

    switch (ch->kind) {
        case RB_CHOICE_SELECT_CARD: {
            /* One row per offered ordinal plus the multi row and the skip row.
             * The ordinals (NOT the mapped zone indices) are what the C answer
             * path expects: rb_resolver_handle_select_card
             * (src/ability/choice/choice_select.c) maps a single answer through
             * filtered_indices itself (map_choice_index in
             * src/ability/choice/choice_payment.c) and the multi path
             * (src/ability/choice/choice_resume.c) maps the whole list. Rust's
             * answer is already a real index, so
             * match_runner.rs:199-217 maps before resuming -- same card, one
             * mapping either way. */
            /* Q359: a multi-name card can appear more than once in
             * filtered_indices -- each ordinal is a distinct answer, so one row
             * per ordinal is emitted, never one row per physical card. */
            int reserve = (ch->allow_skip ? 1 : 0) + (ch->count > 1 ? 1 : 0);
            int room = r->max - r->n - reserve;
            if (room < 0) room = 0;
            int shown = n_opts < room ? n_opts : room;
            /* Name the offered cards: a bare "Card option N" tells a player
               nothing. filtered_indices is the answer the engine maps, and it
               is a zone POSITION for most producers (hand/stage selects) but a
               CARD ID for others (the look pool, discard scans). Resolve it
               position-first and only read it as an id when the zone could not
               be resolved at all. */
            int pl = match_select_card_seat(g, ch);
            int zone_ids[RB_MAX_ZONE];
            int n_zone = 0;
            if (ch->zone && ch->zone[0] && !rb_core_zone_is(ch->zone, RB_CORE_ZONE_LOOKED_AT))
                n_zone = rb_zone_card_ids(g, pl, ch->zone, zone_ids, RB_MAX_ZONE);
            for (int i = 0; i < shown; i++) {
                int pos = i < ch->filtered_indices.n ? ch->filtered_indices.v[i] : -1;
                int cid = -1;
                if (pos >= 0) {
                    if (pos < n_zone)       cid = zone_ids[pos];
                    else if (n_zone == 0)   cid = pos;   /* already a card id */
                }
                char no[48];
                match_card_label(cid, no, sizeof no);
                snprintf(label, sizeof(label), "%d: %s", i + 1, no);
                match_add_answer(r, RB_SETUP_ACT_CHOICE_SELECT, i, NULL, 0, label);
            }
            if (ch->count > 1 && n_opts > 0) {
                int want = ch->count < n_opts ? ch->count : n_opts;
                int picks[RB_MATCH_MAX_INDICES];
                int np = want < RB_MATCH_MAX_INDICES ? want : RB_MATCH_MAX_INDICES;
                for (int i = 0; i < np; i++) picks[i] = i;
                snprintf(label, sizeof(label), "Pick %d card(s)", want);
                match_add_answer(r, RB_SETUP_ACT_CHOICE_SELECT, want, picks, np, label);
            }
            if (ch->allow_skip)
                match_add_skip(r, ch->count == 0 ? "Done (select nothing)" : "Skip");
            break;
        }
        case RB_CHOICE_SELECT_TARGET: {
            int reserve = ch->allow_skip ? 1 : 0;
            int room = r->max - r->n - reserve;
            if (room < 0) room = 0;
            int shown = n_opts < room ? n_opts : room;
            int stk = (ch->target && ch->target[0]) ? rb_select_target_kind_from_str(ch->target) : -1;
            int pay_gate = (stk == RB_STK_PAY_OPTIONAL_COST_SKIP_OPTIONAL_COST ||
                            ch->route == RB_ROUTE_OPTIONAL_COST);
            for (int i = 0; i < shown; i++) {
                label[0] = '\0';
                if (ch->target && ch->target[0] && !strcmp(ch->target, "choice_string")) {
                    snprintf(label, sizeof(label), "%d", i < ch->count ? i + 1 : 67);
                    match_add_answer(r, RB_SETUP_ACT_CHOICE_DECISION, i, NULL, 0, label);
                    continue;
                }
                if (!s_options_without_labels &&
                    match_target_label(g, ch, stk, i, n_opts, label, sizeof label)) {
                    /* rich Rust-equivalent label */
                } else if (i < ch->heart_options.n && ch->heart_options.v[i] && ch->heart_options.v[i][0])
                    snprintf(label, sizeof(label), "%s", ch->heart_options.v[i]);
                else if (i < ch->characters.n && ch->characters.v[i] && ch->characters.v[i][0])
                    snprintf(label, sizeof(label), "%s", ch->characters.v[i]);
                else
                    snprintf(label, sizeof(label), "Option %d", i);
                match_add_answer(r, RB_SETUP_ACT_CHOICE_OPTION, i, NULL, 0, label);
            }
            const char *skip_label = "Skip";
            if (pay_gate) skip_label = "No (skip)";
            else if (stk == RB_STK_POSITION_DESTINATION) skip_label = "Skip (don't change position)";
            if (ch->allow_skip) match_add_skip(r, skip_label);
            break;
        }
        case RB_CHOICE_SELECT_HEART_COLOR: {
            int shown = n_opts < r->max - r->n ? n_opts : r->max - r->n;
            for (int i = 0; i < shown; i++) {
                if (!s_options_without_labels &&
                    match_target_label(g, ch, RB_STK_HEART_COLOR, i, n_opts,
                                       label, sizeof label)) {
                    /* color name from heart_options */
                } else if (i < ch->heart_options.n && ch->heart_options.v[i] && ch->heart_options.v[i][0])
                    snprintf(label, sizeof(label), "%s", ch->heart_options.v[i]);
                else
                    snprintf(label, sizeof(label), "Heart %d", i);
                match_add_answer(r, RB_SETUP_ACT_CHOICE_OPTION, i, NULL, 0, label);
            }
            break;
        }
        case RB_CHOICE_SELECT_POSITION: {
            int shown = n_opts < r->max - r->n ? n_opts : r->max - r->n;
            for (int i = 0; i < shown; i++) {
                int area = ch->filtered_indices.n > i ? ch->filtered_indices.v[i] : i;
                snprintf(label, sizeof(label), "Place at %s", match_area_full(area));
                match_add_answer(r, RB_SETUP_ACT_CHOICE_POSITION, i, NULL, 0, label);
            }
            break;
        }
        case RB_CHOICE_SELECT_AUTO_ABILITY: {
            if (ch->auto_option_queue_index.n > 0) {
                int shown = ch->auto_option_queue_index.n < r->max - r->n
                          ? ch->auto_option_queue_index.n : r->max - r->n;
                for (int i = 0; i < shown; i++) {
                    int qidx = ch->auto_option_queue_index.v[i];
                    label[0] = '\0';
                    if (!s_options_without_labels && g && qidx >= 0 &&
                        qidx < g->queue.n_entries &&
                        g->queue.entries[qidx].card_id >= 0) {
                        char no[48];
                        match_card_label(g->queue.entries[qidx].card_id, no, sizeof no);
                        if (no[0]) snprintf(label, sizeof(label), "%s", no);
                    }
                    if (!label[0] && i < ch->characters.n && ch->characters.v[i] && ch->characters.v[i][0]) {
                        /* rb_emit_auto_ability_choice stores "<card>: <prompt>"
                           here; only use it when the leading card name is ASCII
                           (Japanese names would turn into "???"). */
                        match_ascii_label(ch->characters.v[i], label, sizeof label);
                        if (label[0] == '?') label[0] = '\0';
                    }
                    if (!label[0])
                        snprintf(label, sizeof(label), "Resolve auto ability %d", i + 1);
                    match_add_answer(r, RB_SETUP_ACT_CHOICE_OPTION, i, NULL, 0, label);
                }
            } else {
                match_add_answer(r, RB_SETUP_ACT_CHOICE_OPTION, 0, NULL, 0,
                                 "Take live card 0");
            }
            break;
        }
        default:
            /* Unknown kind: one conservative answer so a caller is never stuck
             * with an empty list while the engine waits for an answer. */
            match_add_answer(r, RB_SETUP_ACT_CHOICE_DECISION, 0, NULL, 0, "Answer 0");
            break;
    }
}

/* -- Public API --*/

int rb_match_start(GameState *g, const uint32_t *deck0, int n0,
                   const uint32_t *deck1, int n1) {
    if (!g || !deck0 || !deck1 || n0 <= 0 || n1 <= 0) return -1;
    if (n0 > RB_MAX_DECK || n1 > RB_MAX_DECK) return -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids0, RB_MAX_DECK);
    RB_TIGHT_HEAP_ARRAY(int, ids1, RB_MAX_DECK);
    if (!ids0 || !ids1) return -1;
#else
    int ids0[RB_MAX_DECK];
    int ids1[RB_MAX_DECK];
#endif
    for (int i = 0; i < n0; i++) ids0[i] = (int)deck0[i];
    for (int i = 0; i < n1; i++) ids1[i] = (int)deck1[i];

    /* match_runner.rs:600-632 build_match_state: build both decks from the
     * card-number lists, add the default energy cards, then create the state
     * and run setup_game. The C deck builder folds the default-energy step into
     * rb_build_deck_from_card_ids (deck_builder.c:59-60), and
     * rb_init_game_from_built_decks is the C twin of the Player/GameState
     * construction followed by setup_game (deck_builder.c:149-168).
     *
     * RECONCILIATION NOTE (include/match_runner.h:64-67): the header expected
     * rb_game_init to still draw both hands and jump to Active. It no longer
     * does -- engine.c:2122-2150 trimmed it to Rust's GameState::new +
     * setup_game, so it parks on RB_PHASE_RPS with no cards drawn, exactly like
     * game_setup.rs:492-498 setup_game. There is therefore nothing to undo
     * here: the ceremony (RPS -> ChooseFirstAttacker -> 6-card opening hands ->
     * mulligans) is driven by the loop through the same actions Rust's host
     * uses (game_setup.rs:1838-1899), which is what rb_match_run_ai /
     * rb_match_choose below do. rb_setup_choose_attacker is never pre-called
     * (header rule). */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbBuiltDeck, built0_heap);
    RB_TIGHT_HEAP_VAR(RbBuiltDeck, built1_heap);
    if (!built0_heap || !built1_heap) return -1;
#define built0 (*built0_heap)
#define built1 (*built1_heap)
#else
    RbBuiltDeck built0;
    RbBuiltDeck built1;
#endif
    memset(&built0, 0, sizeof(built0));
    memset(&built1, 0, sizeof(built1));
    int rc = rb_build_deck_from_card_ids(ids0, (size_t)n0, NULL, 0, &built0);
    if (rc != RB_DECK_BUILD_OK) {
        MATCH_DEBUG("start: P1 deck build failed rc=%d\n", rc);
        return -1;
    }
    rc = rb_build_deck_from_card_ids(ids1, (size_t)n1, NULL, 0, &built1);
    if (rc != RB_DECK_BUILD_OK) {
        MATCH_DEBUG("start: P2 deck build failed rc=%d\n", rc);
        rb_built_deck_clear(&built0);
        return -1;
    }
    rc = rb_init_game_from_built_decks(g, &built0, &built1);
    rb_built_deck_clear(&built0);
    rb_built_deck_clear(&built1);
    if (rc != 0) {
        MATCH_DEBUG("start: rb_init_game_from_built_decks rc=%d\n", rc);
        return -1;
    }
    MATCH_DEBUG("start: phase=%d RPS choices p1=%d p2=%d\n",
                g->phase, g->player1_rps_choice, g->player2_rps_choice);
#ifdef RB_PROFILE_TIGHT
#undef built0
#undef built1
#endif
    return 0;
}

/* Rule 1.2.1: the game ends the moment either player has won or lost, so a
 * set winner (or the DONE phase) is the terminal test everything else uses. */
int rb_match_finished(const GameState *g) {
    return g && (g->winner != -1 || g->phase == RB_PHASE_DONE);
}

static int match_first_can_act(const GameState *g) {
    if (rb_gsc_can_player_act(g, 0)) return 0;
    if (rb_gsc_can_player_act(g, 1)) return 1;
    return -1;
}

int rb_match_decision_seat(const GameState *g) {
    if (!g || rb_match_finished(g)) return -1;
    /* Pending choices are authoritative and route through the engine's own
     * can_player_act (match_runner.rs:677-711; core/game_state/mod.rs:706-784). */
    if (rb_has_pending_choice(g)) return match_first_can_act(g);
    if (rb_setup_is_automatic_phase(g)) return -1;
    /* The C phase machine stores the live-card-set WINDOW in `active` (it has
     * one RB_PHASE_LIVE_SET value for both seats, phase.c:432-446), while Rust
     * stores it in the Phase value and can_player_act keys off the phase
     * (core/game_state/mod.rs:767-778). Read the window's owner from `active`
     * so the two agree.
     *
     * NOTHING ELSE IS SPECIAL-CASED: RockPaperScissors and the mulligan windows
     * go through can_player_act exactly like Rust's routing does. */
    /* Rule 8.2.2 / 8.2.4: the first player sets live cards first and the
     * second player second -- the two LIVE_SET windows the phase machine
     * stores in `active`. */
    if (g->phase == RB_PHASE_LIVE_SET || g->phase == RB_PHASE_LIVE_SET_SECOND)
        return (g->active == 0 || g->active == 1) ? g->active : -1;
    return match_first_can_act(g);
}

const char *rb_match_prompt(const GameState *g) {
    if (!g) return "";
    if (rb_has_pending_choice(g)) {
        const RbChoice *ch = rb_get_pending_choice(g);
        if (ch) {
            /* English first (the header's ASCII-menu contract), then the
             * engine's own text. A prompt that only carries Japanese falls
             * back to it rather than to "" -- the text is the engine's, and
             * this layer has no translation table (the C port has no
             * language.rs English table for prompt bodies). */
            if (ch->description_en && ch->description_en[0]) return ch->description_en;
            if (ch->description && ch->description[0]) return ch->description;
            /* Many SelectCard prompts leave the description empty; name the
               zone and count so the header is not a bare "Choice" above the
               numbered card rows (mirrors the described prompts' wording). */
            if (ch->kind == RB_CHOICE_SELECT_CARD) {
                static char prompt_buf[96];
                const char *zone = (ch->zone && ch->zone[0]) ? rb_desc_zone_label(ch->zone) : "hand";
                snprintf(prompt_buf, sizeof prompt_buf, "Select %d card(s) from %s",
                         ch->count > 0 ? ch->count : 1, zone);
                return prompt_buf;
            }
            /* ConditionalChoice::Effects prompts carry no description in the
               C, but the queued option effects do (rules.c:1881-1900,
               misc.c:3024). Name what the player is actually choosing so the
               header is not a bare "Choice" above descriptive option rows. */
            if (ch->kind == RB_CHOICE_SELECT_TARGET &&
                ch->target && ch->target[0] && !strcmp(ch->target, "choice") &&
                g && rb_resolver_choice_options_count(g) > 0)
                return "Choose an effect";
            if (ch->kind == RB_CHOICE_SELECT_TARGET &&
                ch->target && ch->target[0] && !strcmp(ch->target, "choice_string"))
                return "Choose one";
        }
        return "Choice";
    }
    return rb_phase_name(g->phase);
}

int rb_match_options(const GameState *g, RbMatchOption *out, int max) {
    if (!g || !out || max <= 0) return -1;
    MatchRows rows;
    rows.out = out;
    rows.max = max < RB_MATCH_MAX_OPTIONS ? max : RB_MATCH_MAX_OPTIONS;
    rows.n = 0;
    for (int i = 0; i < RB_MATCH_MAX_OPTIONS; i++) s_row_selected[i] = 0;
    if (rb_has_pending_choice(g)) {
        /* game_setup.rs:911-913: a pending choice ALWAYS overrides the phase. */
        const RbChoice *ch = rb_get_pending_choice(g);
        if (!ch) return 0;
        match_choice_options(g, ch, &rows);
        return rows.n;
    }
    switch (g->phase) {
        case RB_PHASE_RPS:
            match_rps_options(&rows);
            break;
        case RB_PHASE_OPENING:
            match_choose_attacker_options(&rows);
            break;
        case RB_PHASE_MULLIGAN_FIRST:
        case RB_PHASE_MULLIGAN_SECOND:
            match_mulligan_options(g, &rows);
            break;
        case RB_PHASE_LIVE_SET:
        case RB_PHASE_LIVE_SET_SECOND:
            match_live_set_options(g, &rows);
            break;
        case RB_PHASE_MAIN:
            match_main_options(g, &rows);
            break;
        default:
            /* Active / Energy / Draw / Performance / Victory are automatic:
             * Rust's generate_possible_actions returns Vec::new() for them
             * (game_setup.rs:922-924, :930-933) and the caller lets the runner
             * advance. */
            break;
    }

    return rows.n;
}

/* match_runner.rs:648-738 -- advance automatic work until a decision is
 * available or the match ends. Returns 1 if the state moved. */
/* Rule 7.1.2: a turn runs the first-player normal phase, the second-player
 * normal phase and the live phase in order; this walks the automatic phases of
 * that sequence. */
int rb_match_advance(GameState *g) {
    if (!g || rb_match_finished(g)) return 0;
    if (rb_is_loop_detected(g)) {
        MATCH_DEBUG("advance: loop detected at phase=%d turn=%d\n", g->phase, g->turn);
        rb_setup_reset_loop_detection(g);
        return 0;
    }
    uint64_t before = match_progress_signature(g);
    int moved = 0;
    /* game_setup.rs:621-650 settle_auto, WITHOUT the C harness's RPS / Opening
     * auto-pass: rb_setup_settle_auto deliberately advances those two
     * (game_setup.c:438-447 -- it is the headless harness's auto-pass), while
     * Rust's settle_auto stops on every non-automatic phase, RockPaperScissors
     * and ChooseFirstAttacker included (game_setup.rs:626-631 says so). The
     * runner must OFFER those decisions, so it uses Rust's own
     * is_automatic_phase classification. */
    for (int i = 0; i < 500; i++) {
        if (rb_has_pending_choice(g) || !match_ongoing(g)) break;
        if (!rb_setup_is_automatic_phase(g)) break;
        rb_advance_phase(g);
        moved = 1;
    }
    if (rb_match_finished(g)) {
        rb_setup_reset_loop_detection(g);
        return 1;
    }
    if (!rb_has_pending_choice(g)) {
        RbMatchOption one;
        int prev_no_labels = s_options_without_labels;
        s_options_without_labels = 1; /* only n is read, never label */
        int n = rb_match_options(g, &one, 1);
        s_options_without_labels = prev_no_labels;
        if (n <= 0) {
            /* match_runner.rs:670-675 -- no legal actions: advance one phase
             * and continue. */
            rb_advance_phase(g);
            moved = 1;
        }
    }
    rb_setup_reset_loop_detection(g);
    return moved || match_progress_signature(g) != before;
}

static int match_execute_row(GameState *g, const RbMatchOption *row) {
    if (!g || !row) return 0;
    /* Copy the row's payload into the C action struct and dispatch through the
     * ONE C dispatcher (game_setup.c:779 rb_setup_execute_action, the port of
     * game_setup.rs:674 execute_action). Every field is copied; nothing is
     * re-derived here. */
    RbSetupAction a;
    memset(&a, 0, sizeof(a));
    a.type = (RbSetupActionType)row->action_type;
    a.has_card_id = row->has_card_id;
    a.card_id = row->card_id;
    for (int i = 0; i < row->n_card_indices && i < RB_MAX_HAND; i++)
        a.card_indices[i] = row->card_indices[i];
    a.n_card_indices = row->n_card_indices;
    a.has_stage_area_index = row->has_stage_area;
    a.stage_area_index = row->stage_area_index;
    a.use_baton_touch = row->use_baton_touch;
    a.has_ability_index = row->has_ability_index;
    a.ability_index = row->ability_index;

    int rc = rb_setup_execute_action(g, &a);
    /* A Rock/Paper/Scissors gesture is always accepted, but the C resolver
     * returns 0 while the OTHER seat's gesture is still missing (phase.c
     * rb_resolve_rps_if_both_chosen: `if (p1 < 0 || p2 < 0) return 0;`) and
     * returns 0 again on a tie after clearing both. Rust's handle_rps_choice
     * returns Ok(()) in every one of those cases (turn/actions/mod.rs:206-230)
     * and ai_turn ignores the result anyway (match_runner.rs:299-314), so a
     * recorded gesture counts as a taken action here too. */
    if (a.type == RB_SETUP_ACT_ROCK_CHOICE ||
        a.type == RB_SETUP_ACT_PAPER_CHOICE ||
        a.type == RB_SETUP_ACT_SCISSORS_CHOICE)
        return 1;
    return rc;
}

int rb_match_execute_option(GameState *g, const RbMatchOption *opt) {
    if (!g || !opt) return 0;
    MATCH_DEBUG("exec: kind=%d type=%d value=%d multi=%d card=%d area=%d\n",
                opt->kind, opt->action_type, opt->value, opt->multi,
                opt->card_id, opt->stage_area_index);
    return match_execute_row(g, opt);
}

int rb_match_choose(GameState *g, int idx) {
    if (!g) return 0;
    int cap = RB_MATCH_MAX_OPTIONS;
    RbMatchOption *rows = s_scratch_opts;
    int owned = 0;
    if (rows) {
        if (s_scratch_cap < cap) cap = s_scratch_cap;
    } else {
        rows = (RbMatchOption *)malloc((size_t)cap * sizeof(*rows));
        if (!rows) return 0;
        owned = 1;
    }
    /* Only the payload fields of rows[idx] are read below -- never `label`.
       Skipping label construction here removes a card decode per option on
       every AI step (the AI calls rb_match_choose thousands of times per turn). */
    int prev_no_labels = s_options_without_labels;
    s_options_without_labels = 1;
    int n = rb_match_options(g, rows, cap);
    s_options_without_labels = prev_no_labels;
    if (idx < 0 || idx >= n) {
        if (owned) free(rows);
        return 0;
    }
    RbMatchOption chosen = rows[idx];
    if (owned) free(rows);
    MATCH_DEBUG("choose %d/%d: kind=%d type=%d value=%d multi=%d card=%d area=%d\n",
                idx, n, chosen.kind, chosen.action_type, chosen.value, chosen.multi,
                chosen.card_id, chosen.stage_area_index);
    return match_execute_row(g, &chosen);
}

/* -- AI policy --*/

/* match_runner.rs:232-293 ai_pick_action, ported faithfully:
 *   1. a Confirm/Skip mulligan row wins outright (:240-250) -- otherwise the
 *      AI toggles card selections forever and never reaches Main (:295-298);
 *   2. live-set rows: field an UNSELECTED card first (:253-263), then confirm
 *      (:264-269) -- confirming first leaves an empty live zone every game;
 *   3. the weighted heuristic (:272-292): attacks and board presence first,
 *      then card advantage, with a small random tiebreaker. */
static int match_ai_pick_action(const RbMatchOption *opts, int n) {
    if (n <= 0) return -1;
    for (int i = 0; i < n; i++)
        if (opts[i].kind == 0 &&
            (opts[i].action_type == RB_SETUP_ACT_CONFIRM_MULLIGAN ||
             opts[i].action_type == RB_SETUP_ACT_SKIP_MULLIGAN))
            return i;
    int unselected[RB_MATCH_MAX_OPTIONS];
    int n_unselected = 0;
    for (int i = 0; i < n; i++)
        if (opts[i].kind == 0 && opts[i].action_type == RB_SETUP_ACT_SELECT_LIVE_CARD &&
            !s_row_selected[i])
            unselected[n_unselected++] = i;
    if (n_unselected > 0)
        return unselected[rb_rand_range((size_t)n_unselected)];
    for (int i = 0; i < n; i++)
        if (opts[i].kind == 0 && opts[i].action_type == RB_SETUP_ACT_CONFIRM_LIVE_CARD_SET)
            return i;

    int best_idx = 0;
    int best_score = 0;
    for (int i = 0; i < n; i++) {
        int score = 0;
        if (opts[i].kind != 0) score += 10;
        else switch (opts[i].action_type) {
            case RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE: score += 100; break;
            case RB_SETUP_ACT_USE_ABILITY:          score += 80;  break;
            case RB_SETUP_ACT_SET_LIVE_CARD:        score += 70;  break;
            case RB_SETUP_ACT_CONFIRM_MULLIGAN:
            case RB_SETUP_ACT_SKIP_MULLIGAN:        score += 200; break;
            case RB_SETUP_ACT_CONFIRM_LIVE_CARD_SET: score += 150; break;
            case RB_SETUP_ACT_ENERGY_CHARGE:        score += 40;  break;
            case RB_SETUP_ACT_PASS_REMAINING:       score += 30;  break;
            default:                               score += 10;  break;
        }
        score += (int)rb_rand_range(10);
        if (score > best_score) {
            best_score = score;
            best_idx = i;
        }
    }
    return best_idx;
}

/* match_runner.rs:111-220 ai_handle_choice: answer the pending prompt with a
 * legal index derived from the prompt's own data. The C answer conventions
 * (ordinals for SelectCard, raw index for everything else) are documented at
 * match_choice_options above. */
static int match_ai_answer_choice(GameState *g) {
    const RbChoice *ch = rb_get_pending_choice(g);
    if (!ch) return 1;
    int n = match_choice_option_count(g, ch);
    if (n < 1) n = 1;
    switch (ch->kind) {
        case RB_CHOICE_SELECT_CARD: {
            int n_cand = match_select_card_candidate_count(g, ch);
            if (n_cand <= 0)
                return rb_resume_with_choice_indices(g, NULL, 0) >= 0;
            if (ch->count <= 1)
                return rb_resume_with_choice(g, (int)rb_rand_range((size_t)n_cand)) >= 0;
            int want = ch->count < n_cand ? ch->count : n_cand;
            if (want > RB_MAX_ZONE) want = RB_MAX_ZONE;
            int picked[RB_MAX_ZONE];
            int seen[RB_MAX_ZONE];
            memset(seen, 0, sizeof(seen));
            int got = 0;
            while (got < want) {
                int idx = (int)rb_rand_range((size_t)n_cand);
                if (seen[idx]) {
                    int all = 1;
                    for (int i = 0; i < n_cand; i++) if (!seen[i]) { all = 0; break; }
                    if (all) break;
                    continue;
                }
                seen[idx] = 1;
                picked[got++] = idx;
            }
            if (got <= 0)
                return rb_resume_with_choice_indices(g, NULL, 0) >= 0;
            return rb_resume_with_choice_indices(g, picked, got) >= 0;
        }
        case RB_CHOICE_SELECT_TARGET:
            return rb_resume_with_choice(g, (int)rb_rand_range((size_t)n)) >= 0;
        case RB_CHOICE_SELECT_HEART_COLOR:
            return rb_resume_with_choice(g, (int)rb_rand_range((size_t)n)) >= 0;
        case RB_CHOICE_SELECT_POSITION:
            return rb_resume_with_choice(g, (int)rb_rand_range((size_t)n)) >= 0;
        case RB_CHOICE_SELECT_AUTO_ABILITY:
            /* n_auto_options > 0: the Rule 9.5.3 ordering list; == 0: the live
             * success pick, answered with a live-zone index (0 is offered). */
            return rb_resume_with_choice(g, (int)rb_rand_range((size_t)n)) >= 0;
        default:
            return rb_resume_with_choice(g, 0) >= 0;
    }
}

int rb_match_ai_step(GameState *g) {
    if (!g || rb_match_finished(g)) return 0;
    /* match_runner.rs:655-668 -- the head of one loop iteration. */
    /* Rule 10.3.1: a player with 3+ cards in the success live zone wins by
     * rule processing; Rule 1.2.1 ends the game at that moment. */
    rb_check_victory_condition(g);
    if (rb_match_finished(g)) return 0;
    if (rb_is_loop_detected(g)) {
        /* match_runner.rs:665-668 stops the match on a detected loop. */
        MATCH_DEBUG("loop detected at phase=%d turn=%d\n", g->phase, g->turn);
        rb_setup_reset_loop_detection(g);
        return 0;
    }
    if (rb_has_pending_choice(g)) {
        int ok = match_ai_answer_choice(g);
        if (!ok)
            MATCH_DEBUG("choice answer refused kind=%d phase=%d turn=%d\n",
                        rb_get_pending_choice(g) ? rb_get_pending_choice(g)->kind : -1,
                        g->phase, g->turn);
        /* match_runner.rs:710 resets after every answered choice. */
        rb_setup_reset_loop_detection(g);
        return ok;
    }
    int cap = RB_MATCH_MAX_OPTIONS;
    RbMatchOption *opts = s_scratch_opts;
    int owned = 0;
    if (opts) {
        if (s_scratch_cap < cap) cap = s_scratch_cap;
    } else {
        opts = (RbMatchOption *)malloc((size_t)cap * sizeof(*opts));
        if (!opts) return 0;
        owned = 1;
    }
    s_options_without_labels = 1;
    int n = rb_match_options(g, opts, cap);
    s_options_without_labels = 0;
    if (n <= 0) {
        if (owned) free(opts);
        int adv = rb_match_advance(g);
        if (!adv) MATCH_DEBUG("advance refused phase=%d turn=%d\n", g->phase, g->turn);
        return adv;
    }
    int pick = match_ai_pick_action(opts, n);
    if (pick < 0) {
        if (owned) free(opts);
        MATCH_DEBUG("no pick among n=%d\n", n);
        return 0;
    }
    MATCH_DEBUG("ai pick %d/%d type=%d\n", pick, n, opts[pick].action_type);
    RbMatchOption picked_row = opts[pick];
    RbMatchOption pass_row;
    int has_pass = 0;
    for (int i = 0; i < n; i++) {
        if (i == pick) continue;
        if (opts[i].kind == 0 && opts[i].action_type == RB_SETUP_ACT_PASS) {
            pass_row = opts[i];
            has_pass = 1;
            break;
        }
    }
    if (owned) free(opts);
    int ok = match_execute_row(g, &picked_row);
    /* If the chosen row was refused by the executor (e.g., an offered baton
     * play or ability whose cost/condition failed at dispatch time), fall back
     * to another row — preferring Pass — instead of returning 0 and letting the
     * AI re-pick the same refused row forever. */
    if (!ok) {
        MATCH_DEBUG("choose refused pick=%d type=%d phase=%d turn=%d\n",
                    pick, picked_row.action_type, g->phase, g->turn);
        if (has_pass) ok = match_execute_row(g, &pass_row);
    }
    /* match_runner.rs:733 reset_loop_detection, then :734 settle_auto. */
    rb_setup_reset_loop_detection(g);
    if (!ok) return 0;
    for (int i = 0; i < 500; i++) {
        if (rb_has_pending_choice(g) || !match_ongoing(g)) break;
        if (!rb_setup_is_automatic_phase(g)) break;
        rb_advance_phase(g);
    }
    return 1;
}

int rb_match_run_ai(GameState *g, int max_steps, int *finished) {
    if (finished) *finished = 0;
    if (!g || max_steps <= 0) return 0;
    int steps = 0;
    int stuck = 0;
    int have_sig = 0;
    uint64_t last_sig = 0;
    while (steps < max_steps && !rb_match_finished(g)) {
        uint64_t sig = match_progress_signature(g);
        if (have_sig && sig == last_sig) {
            if (++stuck > 64) {
                MATCH_DEBUG("run_ai: no progress after %d steps at phase=%d turn=%d\n",
                            steps, g->phase, g->turn);
                break;
            }
        } else {
            stuck = 0;
        }
        last_sig = sig;
        have_sig = 1;
        if (!rb_match_ai_step(g)) break;
        steps++;
    }
    if (finished) *finished = rb_match_finished(g);
    MATCH_DEBUG("run_ai: steps=%d finished=%d winner=%d phase=%d turn=%d\n",
                steps, finished ? *finished : rb_match_finished(g),
                g->winner, g->phase, g->turn);
    return steps;
}

int rb_match_run_ai_seat(GameState *g, int seat, int max_steps) {
    if (!g || max_steps <= 0) return 0;
    int steps = 0;
    int stuck = 0;
    int have_sig = 0;
    uint64_t last_sig = 0;
    while (steps < max_steps && !rb_match_finished(g)) {
        /* The SAME routing the menu uses -- every phase the runner offers is
         * covered (RPS, second mulligan, live-set window, main), not just the
         * ones keyed off g->active. The old helper tested g->active != 0, so
         * on a pre-game decision owned by P2 it returned 0 while the shell was
         * waiting for the AI: the screen redrew the same "AI THINKING" frame
         * forever. */
        int who = rb_match_decision_seat(g);
        if (who < 0) {
            /* Automatic work pending: settle it (bounded by max_steps). */
            if (!rb_match_advance(g)) break;
            steps++;
            continue;
        }
        if (seat >= 0 && who != seat) break;
        uint64_t sig = match_progress_signature(g);
        if (have_sig && sig == last_sig) {
            if (++stuck > 64) {
                MATCH_DEBUG("run_ai_seat: no progress after %d steps at phase=%d turn=%d seat=%d\n",
                            steps, g->phase, g->turn, seat);
                break;
            }
        } else {
            stuck = 0;
        }
        last_sig = sig;
        have_sig = 1;
        if (!rb_match_ai_step(g)) {
            MATCH_DEBUG("run_ai_seat: ai_step stopped after %d steps at phase=%d turn=%d seat=%d\n",
                        steps, g->phase, g->turn, seat);
            break;
        }
        steps++;
    }
    MATCH_DEBUG("run_ai_seat: seat=%d steps=%d finished=%d phase=%d turn=%d\n",
                seat, steps, rb_match_finished(g), g->phase, g->turn);
    return steps;
}

int rb_match_option_card_id(const GameState *g, const RbMatchOption *opt) {
    if (!g || !opt) return -1;
    /* Phase rows (Play / Use ability / mulligan / live set) carry card_id. */
    if (opt->kind == 0 && opt->has_card_id && opt->card_id >= 0)
        return opt->card_id;
    /* SelectCard answer rows carry the ordinal in value; resolve it through
       filtered_indices and the prompt's zone exactly as match_choice_options
       does (position-first, card id only when the zone cannot be resolved). */
    if (opt->kind == 1 && rb_has_pending_choice(g)) {
        const RbChoice *ch = rb_get_pending_choice(g);
        if (ch && ch->kind == RB_CHOICE_SELECT_CARD) {
            int i = opt->value;
            if (i >= 0 && i < ch->filtered_indices.n) {
                int pos = ch->filtered_indices.v[i];
                int pl = match_select_card_seat(g, ch);
                int zone_ids[RB_MAX_ZONE];
                int n_zone = 0;
                if (ch->zone && ch->zone[0] && !rb_core_zone_is(ch->zone, RB_CORE_ZONE_LOOKED_AT))
                    n_zone = rb_zone_card_ids(g, pl, ch->zone, zone_ids, RB_MAX_ZONE);
                if (pos >= 0) {
                    if (pos < n_zone)     return zone_ids[pos];
                    if (n_zone == 0)      return pos;   /* already a card id */
                }
            }
        }
    }
    return -1;
}
