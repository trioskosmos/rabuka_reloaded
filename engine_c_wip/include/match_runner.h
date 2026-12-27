#ifndef RB_MATCH_RUNNER_H
#define RB_MATCH_RUNNER_H

/* ── Match runner: the headless decision layer (C twin of Rust's
 *    engine/src/game/match_runner.rs + game_setup::generate_possible_actions) ──
 *
 * The C engine can resolve a whole turn (rb_turn) but it never actually plays:
 * the Main phase and the live-card-set windows are deliberately passed, so a
 * game loops on an empty board. Rust's embedded frontends (Wii/3DS/DS/...) do
 * not use a turn machine at all -- they drive the match decision by decision:
 *
 *     loop {
 *         settle automatic work; check the result;
 *         if a prompt is pending  -> answer it (AI or the player);
 *         else                    -> generate the legal actions, take one;
 *     }
 *
 * This header is that loop's C surface. It exists so a console shell (the
 * Dreamcast port first) can render and drive a real match without owning any
 * game rules: the shell only draws rb_match_prompt/rb_match_options and sends
 * controller input back through rb_match_choose.
 *
 * All strings are ASCII menu text (card NAMES are Japanese UTF-8 and the
 * console BIOS font cannot render them; labels use card numbers).
 */

#include "rabuka_internal.h"

/* One row of the current decision: a legal action, a prompt answer, or skip.
   For a phase action it carries the executable payload of Rust's
   ActionParameters (engine/src/game/game_setup.rs:390-415): execute_action
   reads exactly action_type, card_id, card_indices, stage_area_index,
   use_baton_touch and ability_index (game_setup.rs:681-693), so all six must
   survive from the generator to the executor. */
#define RB_MATCH_MAX_INDICES 8
#ifdef RB_PROFILE_TIGHT
#define RB_MATCH_LABEL_CAP 44
#else
#define RB_MATCH_LABEL_CAP 96
#endif
typedef struct {
    int  kind;          /* 0 = phase action, 1 = prompt answer, 2 = skip/decline */
    int  action_type;   /* RbSetupActionType for kind 0 */

    int  has_card_id;
    int  card_id;                              /* ActionParameters.card_id */
    int  card_indices[RB_MATCH_MAX_INDICES];    /* ActionParameters.card_indices */
    int  n_card_indices;
    int  has_stage_area;
    int  stage_area_index;
    int  use_baton_touch;
    int  has_ability_index;
    int  ability_index;

    int  value;         /* answer value for kind 1/2 (index the engine takes) */
    int  multi;         /* 1 = answer via rb_resume_with_choice_indices */
    char label[RB_MATCH_LABEL_CAP];     /* ASCII menu label */
} RbMatchOption;

#ifdef RB_PROFILE_TIGHT
#define RB_MATCH_MAX_OPTIONS 24
#else
#define RB_MATCH_MAX_OPTIONS 32
#endif

/* Optional: register a caller-owned scratch buffer (e.g. static .bss on low-RAM
 * consoles) so rb_match_ai_step / rb_match_choose never place RbMatchOption[]
 * on the call stack. Pass NULL to revert to default allocation. */
void rb_match_set_scratch(RbMatchOption *buf, int cap);

/* Start a fresh match from two decks given as card-record indices.
 *
 * Runs the whole pre-game ceremony faithfully (initial energy, the RPS
 * decision, first/second attacker, opening hands, mulligans) up to the first
 * decision point, leaving the game at RockPaperScissors with options.
 * Returns 0 on success, -1 on a load/setup failure.
 *
 * NOTE: rb_game_init (engine.c) currently draws both opening hands and jumps
 * to Active; the ceremony in game_setup.c expects to do that itself. This
 * function owns reconciling the two -- callers must not pre-call
 * rb_setup_choose_attacker on top of it. */
int rb_match_start(GameState *g, const uint32_t *deck0, int n0,
                   const uint32_t *deck1, int n1);

/* Is the match over (a winner, a draw, or the done phase)? */
int rb_match_finished(const GameState *g);

/* Whose decision is it? 0 = P1, 1 = P2, -1 = nobody (automatic work pending).
 * Mirrors Rust's can_player_act routing (the engine is the single source of
 * truth for who must answer a choice). */
int rb_match_decision_seat(const GameState *g);

/* The current prompt/phase text, ASCII (English), for the menu title. Never
 * NULL; returns the phase name when no prompt is pending. */
const char *rb_match_prompt(const GameState *g);

/* Fill the rows the current decision offers (a pending prompt first, else the
 * phase's legal actions). Returns the row count (0 = nothing to decide -- the
 * caller should call rb_match_advance), or -1 on an unsupported state.
 * `out` must have room for `max` rows. */
int rb_match_options(const GameState *g, RbMatchOption *out, int max);

/* Advance automatic work (settle_auto / auto_advance_one / phase advance) until
 * a decision is available or the match ends. Returns 1 if the state moved. */
int rb_match_advance(GameState *g);

/* Execute row `idx` of the current rb_match_options list.
 * Returns 1 when the state advanced, 0 when the row was rejected. */
int rb_match_choose(GameState *g, int idx);

/* Execute an already-built RbMatchOption directly without re-running
 * rb_match_options(). Used by console_shell.c when the caller already has
 * opts[sel] in hand (cuts human-input latency in half on slow CPUs). */
int rb_match_execute_option(GameState *g, const RbMatchOption *opt);

/* AI policy (Rust ai_pick_action / ai_handle_choice): pick and execute one
 * decision for whichever seat is acting. Returns 1 if it acted. */
int rb_match_ai_step(GameState *g);

/* Let the AI take every step that belongs to `seat` (0/1), or to any seat when
 * `seat` is negative, until the decision belongs to someone else, the match
 * ends, or `max_steps` is reached. Automatic work is advanced on the way.
 * Seat routing is rb_match_decision_seat's, so this covers the whole ceremony.
 * Returns the steps taken. */
int rb_match_run_ai_seat(GameState *g, int seat, int max_steps);

/* Card represented by one row of rb_match_options(), or -1 when the row does
 * not name a card. Console shells use this to show an ability-preview line for
 * the highlighted row (mirroring Rust's choice_renderer.rs:288-297). For a
 * SelectCard answer row the ordinal is resolved through filtered_indices and
 * the prompt's zone just as match_choice_options does. */
int rb_match_option_card_id(const GameState *g, const RbMatchOption *opt);

/* Convenience: rb_match_run_ai_seat(g, 1, max_steps) -- the human is seat 0. */
int rb_match_run_ai_until_human(GameState *g, int max_steps);

/* Drive a whole match with the AI on both seats until it ends.
 * Returns the steps taken; *finished is set to rb_match_finished's value. */
int rb_match_run_ai(GameState *g, int max_steps, int *finished);

#endif /* RB_MATCH_RUNNER_H */
