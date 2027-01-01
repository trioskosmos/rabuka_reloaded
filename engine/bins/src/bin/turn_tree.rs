//! turn_tree — how big is a turn, and what is the search shape that follows?
//!
//! Four modes, one job each:
//!
//!   --tree      count the line space: nodes, distinct states, duplication.
//!   --matrix K  one-turn (two-turn, really) simultaneous-move search: our top
//!               K plays against their top K replies, solved by regret matching.
//!   --audit N   sweep every Main phase in N deals and count what the policy
//!               throws away.
//!   (default)   the viewer: one position, its plays, and what each leaves.
//!
//! Nothing here is registered in the ladder and no `vN` exists for it.
//!
//! ## The policy is the network, and only the network
//!
//! v7 and v8 were removed from this binary on 2026-11-19. Every decision —
//! Main, live set, mulligan, prompts — is `PolicyNet`'s argmax over its action
//! logits, through the same code path `ppo_collect` uses. The previous version
//! finished each line with v7's Main argmax and v8's live solver, which meant
//! every label it produced was "what v7 does next" — the exact imitation this
//! tool exists to replace.
//!
//! Toggle windows (mulligan, live set) are set choices, not sequences: a
//! stateless argmax over `[x] card` flips the same card forever. See
//! `Brain::choose_set`.
//!
//! ## Assumptions
//!
//! **Perfect information for the tree; the network's own information for the
//! policy.** The explorer reads the whole state including deck order. The
//! network consumes `PublicObservation`; `oracle_features` is train-only and
//! never reaches the exported forward pass.
//!
//! **The opponent passes in the viewer.** Every viewer row is a CEILING, never
//! a win rate. `--matrix` is the mode that lets them answer.
//!
//! **Turns are sequential.** Only one player acts per turn number, so the
//! opponent's reply to our turn is in the next turn. That is why `--matrix`
//! resolves at horizon 2: at horizon 1 the reply is unreachable and every cell
//! of the payoff table comes out identical.
//!
//! ## Reproducing a position
//!
//! `--seed S --game G --turn T --seat N` replays the deal `(S, G)` — the same
//! deal `bot_arena` gives game `G` at seed `S` — until turn `T`'s Main phase
//! for seat `N`. Same arguments, same position, every time.
//!
//! Usage:
//!   cargo run --release --bin turn_tree -- --tree --game 9 --turn 2 --depth 8 --weights W
//!   cargo run --release --bin turn_tree -- --matrix 4 --game 9 --turn 2 --weights W
//!   cargo run --release --bin turn_tree -- --audit 3 --branch 0 --weights W
//!
//! Run from `engine/`: decks and cards resolve relative to it.

use std::fmt::Write as _;
use std::sync::Arc;

use rabuka_engine::bin_common::{classify_winner, execute_and_settle, fresh_database, load_deck, GameOutcome};
use rabuka_engine::bot::encoding::ActionEncoding;
use rabuka_engine::bot::neural::PolicyNet;
use rabuka_engine::bot::observation::PublicObservation;
use rabuka_engine::bot::v8_model;
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_setup::{self, Action, ActionType};
use rabuka_engine::game_state::{GameResult, GameState, Phase};
use rabuka_engine::rng::Lcg;
use rabuka_engine::turn::TurnEngine;

/// Hard ceiling on engine steps per line. A turn is ~40 decisions; 400 is an
/// order of magnitude of headroom, and hitting it is reported rather than
/// silently truncating the line.
const MAX_STEPS: usize = 400;

// ── the policy that finishes the turn ───────────────────────────────────────

/// The only policy in this binary: `PolicyNet`, argmax over its action logits.
///
/// v7 and v8 are gone from the rollout entirely. They used to finish the Main
/// phase and commit the live set, which meant every line this tool priced was
/// "what v7 does next" — the exact imitation the tool is supposed to replace.
/// A label produced under v7's tail teaches a scorer to reproduce v7's blind
/// spots, so the tail is now the same network that is being trained.
///
/// The same code path as `ppo_collect`'s decision step: encode the public
/// observation, encode each action against it, take the argmax of the logits.
/// Nothing here reimplements the net; a reimplementation would drift from the
/// thing under test.
struct Brain {
    net: PolicyNet,
    /// Decisions taken through this policy. Reported, because a rollout that
    /// silently fell back to `actions.first()` would look like it worked.
    calls: std::cell::Cell<usize>,
}

impl Brain {
    fn new(weights: Option<&str>) -> Result<Self, String> {
        let mut net = PolicyNet::new();
        if let Some(path) = weights {
            net.load_weights(path)
                .map_err(|e| format!("load weights {path}: {e}"))?;
        } else {
            net.init_random(0x5EED_1234_ABCD_0001);
        }
        Ok(Self { net, calls: std::cell::Cell::new(0) })
    }

    /// The net's logits for this decision, and its value estimate for the state.
    fn score(&self, gs: &GameState, actions: &[Action], me: u8) -> (Vec<f32>, f32) {
        let obs = PublicObservation::from_state(gs, me);
        let enc_state = self.net.encode_state(&obs);
        let action_encs: Vec<ActionEncoding> = actions
            .iter()
            .map(|a| ActionEncoding::from_action(a, &obs))
            .collect();
        self.net.evaluate_actions(&enc_state, &action_encs)
    }

    /// Argmax of the policy logits. Ties break on the earliest action, which is
    /// the order `generate_possible_actions` produced — deterministic, and the
    /// same rule the arena's greedy evaluation uses.
    fn choose(&self, gs: &GameState, actions: &[Action], me: u8) -> Action {
        self.calls.set(self.calls.get() + 1);
        if actions.len() == 1 {
            return actions[0].clone();
        }
        if let Some(a) = self.choose_set(gs, actions, me) {
            return a;
        }
        let (logits, _) = self.score(gs, actions, me);
        if logits.len() != actions.len() {
            return actions[0].clone();
        }
        let mut best = 0usize;
        for i in 1..logits.len() {
            if logits[i] > logits[best] {
                best = i;
            }
        }
        actions[best].clone()
    }

    /// Toggle windows (mulligan, live-card set) are a SET choice wearing a
    /// sequence of buttons. A stateless argmax over `[x] card` / `[ ] card`
    /// flips the same card forever — measured: the trained net looped 20,000
    /// steps in `MulliganFirstAttacker` without ever pressing Continue. So the
    /// window is solved as a set: greedily add the toggle whose resulting
    /// Confirm the net scores highest, stop when nothing improves, confirm.
    ///
    /// The net was never trained on these windows (`ppo_collect` routes them to
    /// the setup routine), so its opinion here is weak. It is still the net's
    /// opinion and not v7's or v8's, which is the requirement; the weakness is
    /// reported rather than papered over.
    fn choose_set(&self, gs: &GameState, actions: &[Action], me: u8) -> Option<Action> {
        let terminal = |a: &Action| {
            matches!(
                a.action_type,
                ActionType::ConfirmMulligan
                    | ActionType::SkipMulligan
                    | ActionType::ConfirmLiveCardSet
                    | ActionType::FinishLiveCardSet
                    | ActionType::SkipLiveCardSet
            )
        };
        if !actions.iter().any(terminal) {
            return None;
        }
        // The logit the net gives the terminal action in `state`, which is the
        // number this window is actually choosing.
        let confirm_score = |state: &GameState| -> f32 {
            let acts = game_setup::generate_possible_actions(state);
            let (logits, _) = self.score(state, &acts, me);
            acts.iter()
                .zip(logits)
                .filter(|(a, _)| terminal(a))
                .map(|(_, l)| l)
                .fold(f32::NEG_INFINITY, f32::max)
        };
        let mut best_state = gs.clone();
        let mut best = confirm_score(gs);
        // At most one pass per selectable card: each step toggles a card that
        // is not yet in the desired state, so the loop cannot revisit one.
        for _ in 0..actions.len() {
            let mut improved = false;
            for a in actions.iter().filter(|a| !terminal(a)) {
                let mut trial = best_state.clone();
                if execute_and_settle(&mut trial, a).is_err() {
                    continue;
                }
                let score = confirm_score(&trial);
                if score > best {
                    best = score;
                    best_state = trial;
                    improved = true;
                }
            }
            if !improved {
                break;
            }
        }
        // One step of the greedy path: the toggle that moved us toward the
        // chosen set, or the terminal action once we are there.
        let acts = game_setup::generate_possible_actions(gs);
        if let Some(t) = acts.iter().find(|a| terminal(a)) {
            // Already at the chosen selection: confirm.
            let (logits, _) = self.score(gs, &acts, me);
            let at_best = acts
                .iter()
                .zip(&logits)
                .filter(|(a, _)| terminal(a))
                .map(|(_, l)| *l)
                .fold(f32::NEG_INFINITY, f32::max);
            if (at_best - best).abs() < 1e-6 {
                return Some(t.clone());
            }
        }
        for a in acts.iter().filter(|a| !terminal(a)) {
            let mut trial = gs.clone();
            if execute_and_settle(&mut trial, a).is_err() {
                continue;
            }
            if confirm_score(&trial) >= best {
                return Some(a.clone());
            }
        }
        acts.iter().find(|a| terminal(a)).cloned()
    }

    /// A fingerprint of the STATE, from both seats, with the path left out.
    ///
    /// The first version of this hashed `encode_state`'s output, which was
    /// wrong: the obs-v2 encoding includes `history` — the last N decisions —
    /// so two states reached by different orders of the same plays hashed
    /// differently and the measured duplication came out at 1.04x. History is
    /// the path, not the position. This hashes the position.
    ///
    /// Deck order IS hashed, in order, because it decides what gets drawn next
    /// and that is exactly what makes two lines differ. Hands, waitrooms and
    /// the live/success zones are sorted: their internal order is not
    /// meaningful, and hashing it would resurrect the same path problem.
    fn key(&self, gs: &GameState) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // Both seats: each player's own view carries their own deck order, and
        // the opponent's copy of it is masked.
        for seat in [0u8, 1u8] {
            let obs = PublicObservation::from_state(gs, seat);
            obs.current_phase.hash(&mut h);
            obs.turn_number.hash(&mut h);
            obs.active_player.hash(&mut h);
            obs.can_current_player_act.hash(&mut h);
            obs.pending_choice.hash(&mut h);
            obs.pending_choice_kind.hash(&mut h);
            obs.pending_choice_option_count.hash(&mut h);
            obs.mulligan_selected_count.hash(&mut h);
            obs.live_card_selected_count.hash(&mut h);
            obs.ability_queue_len.hash(&mut h);
            obs.ability_queue_current_card.hash(&mut h);
            obs.ability_queue_current_ability.hash(&mut h);
            obs.resolution_zone.hash(&mut h);
            hash_view(&mut h, &obs.me);
        }
        h.finish()
    }

    /// The net's value for the position as it stands, for the report's value
    /// column. This replaces `v8_live`'s `p_pass`/`value`, which were a
    /// different model's currency and could not be compared across rows that
    /// the net itself scored.
    fn value(&self, gs: &GameState, me: u8) -> f32 {
        let obs = PublicObservation::from_state(gs, me);
        let enc_state = self.net.encode_state(&obs);
        self.net.evaluate_state_value(&enc_state)
    }
}

/// Hash one seat's view. See [`Brain::key`] for why hands and zones are sorted
/// and the deck is not.
fn hash_view(h: &mut impl std::hash::Hasher, v: &rabuka_engine::bot::observation::PlayerView) {
    use std::hash::Hash;
    let mut hand = v.hand.clone();
    hand.sort_unstable();
    hand.hash(h);
    v.stage.hash(h);
    v.stage_waited.hash(h);
    v.under_cards.hash(h);
    let mut energy = v.energy_zone.clone();
    energy.sort_unstable();
    energy.hash(h);
    v.active_energy_count.hash(h);
    let mut waitroom = v.waitroom.clone();
    waitroom.sort_unstable();
    waitroom.hash(h);
    let mut success = v.success_zone.clone();
    success.sort_unstable();
    success.hash(h);
    let mut live = v.live_zone.clone();
    live.sort_unstable();
    live.hash(h);
    v.main_deck_size.hash(h);
    // NOT sorted: the deck is a sequence, and the next draw is a different
    // position from the one after it.
    v.main_deck_composition.hash(h);
    v.energy_deck_size.hash(h);
}

struct Opts {
    seed: u32,
    game: u32,
    turn: u8,
    seat: u8,
    deck: String,
    deck2: Option<String>,
    branch: usize,
    depth: usize,
    omniscient: bool,
    scan: bool,
    audit: u32,
    /// Measure the size of the line space instead of pricing one position.
    tree: bool,
    /// One-turn simultaneous-move search: K plays each side, solved by regret
    /// matching. 0 = off.
    matrix: usize,
    /// Node ceiling for `--tree`, so a pathological position reports rather
    /// than running until the machine gives up.
    tree_cap: usize,
    lines: bool,
    html: Option<String>,
    text: Option<String>,
    /// Trained `PolicyNet` weights. Without this the net is randomly
    /// initialised, which is reported — a random policy still finishes a turn,
    /// so a missing file must not look like a working run.
    weights: Option<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            seed: 11,
            game: 1,
            turn: 4,
            seat: 0,
            deck: "5CP3Z idou".to_string(),
            deck2: None,
            branch: 6,
            depth: 1,
            omniscient: false,
            scan: false,
            audit: 0,
            tree: false,
            matrix: 0,
            tree_cap: 2_000_000,
            lines: false,
            html: None,
            text: None,
            weights: None,
        }
    }
}

impl Opts {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut o = Opts::default();
        let mut i = 0usize;
        while i < args.len() {
            let flag = args[i].as_str();
            let mut value = |name: &str| -> Result<String, String> {
                i += 1;
                args.get(i)
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match flag {
                "--seed" => o.seed = value("--seed")?.parse().map_err(|_| "bad --seed")?,
                "--game" => o.game = value("--game")?.parse().map_err(|_| "bad --game")?,
                "--turn" => o.turn = value("--turn")?.parse().map_err(|_| "bad --turn")?,
                "--seat" => o.seat = value("--seat")?.parse().map_err(|_| "bad --seat")?,
                "--deck" => o.deck = value("--deck")?,
                "--deck2" => o.deck2 = Some(value("--deck2")?),
                "--branch" => {
                    o.branch = value("--branch")?.parse().map_err(|_| "bad --branch")?
                }
                "--depth" => o.depth = value("--depth")?.parse().map_err(|_| "bad --depth")?,
                "--html" => o.html = Some(value("--html")?),
                "--text" => o.text = Some(value("--text")?),
                "--omniscient" => o.omniscient = true,
                "--scan" => o.scan = true,
                "--tree" => o.tree = true,
                "--matrix" => {
                    o.matrix = value("--matrix")?.parse().map_err(|_| "bad --matrix")?
                }
                "--tree-cap" => {
                    o.tree_cap = value("--tree-cap")?.parse().map_err(|_| "bad --tree-cap")?
                }
                "--audit" => o.audit = value("--audit")?.parse().map_err(|_| "bad --audit")?,
                "--lines" => o.lines = true,
                "--weights" => o.weights = Some(value("--weights")?),
                "-h" | "--help" => {
                    println!("{}", USAGE);
                    std::process::exit(0);
                }
                other => return Err(format!("unknown argument {other}\n\n{USAGE}")),
            }
            i += 1;
        }
        if o.seat > 1 {
            return Err("--seat must be 0 or 1".into());
        }
        if o.depth == 0 {
            return Err("--depth must be at least 1".into());
        }
        Ok(o)
    }
}

const USAGE: &str = "\
turn_tree — list the plays available in one Main phase and what each leaves you with.

  --seed N        base seed (the deal is a pure function of seed and game)
  --game N        game index within that seed
  --turn N        turn number to stop at (1-based); default 4
  --seat N        0 = P1, 1 = P2; the seat whose Main phase is explored
  --deck NAME     decklist name under web_ui/decks (default: 5CP3Z idou)
  --deck2 NAME    different decklist for the other seat
  --branch N      plays to keep at each node; 0 = every legal action (default 6)
  --depth N       how many of YOUR plays to branch on (default 1)
  --lines         print each line's full play sequence under the table
  --omniscient    price the check against the opponent's real hand (cheats)
  --scan          list every Main phase in the deal instead of exploring one
  --audit N       audit every Main phase in games 1..N: how often the policy's
                  own play throws away a placement another play gets
  --matrix K      one-turn simultaneous-move search: our top K plays against
                  their top K replies, solved by regret matching. This is the
                  shape that actually plays well; --depth is a viewer.
  --tree          measure the line space: nodes, distinct states and the
                  duplication ratio at each depth. Does not price anything.
  --tree-cap N    node ceiling for --tree (default 2000000)
  --weights PATH  PolicyNet weights (schema v8). Default: random init, which
                  is reported in the header because it is not a real policy.
  --html PATH     write the report as HTML
  --text PATH     write the text report to a file as well as stdout";

/// Which seat is deciding right now. Pending ability choices can be decided by
/// the non-active player, so the active seat is not enough on its own — the
/// same rule `bot_arena::decision_player` uses.
fn decider(gs: &GameState) -> u8 {
    if gs.has_pending_choice() {
        if gs.can_player_act(0) {
            return 0;
        }
        if gs.can_player_act(1) {
            return 1;
        }
    }
    gs.active_player_index()
}

// ── replaying to the position ───────────────────────────────────────────────

/// Drive the game forward with v8 in both seats, calling `on_main` at every
/// Main phase (either seat) before acting. Returning `true` from `on_main`
/// stops the drive with the game parked on that decision.
///
/// RPS and the attacker-order pick are engine-controlled exactly as in the
/// arena (the same LCG draws, and the same S6 default where the RPS winner
/// takes second WITHOUT a draw), so the deal and the opening are the ones the
/// arena would have produced for `(seed, game)`.
fn drive(
    gs: &mut GameState,
    rng: &mut Lcg,
    brain: &Brain,
    mut on_main: impl FnMut(&GameState) -> bool,
) -> Result<(), String> {
    let mut last: Vec<String> = Vec::new();
    for _ in 0..20_000 {
        TurnEngine::check_victory_condition(gs);
        if gs.game_result != GameResult::Ongoing {
            return Ok(());
        }
        if gs.current_phase == Phase::Main && !gs.has_pending_choice() && on_main(gs) {
            return Ok(());
        }
        if game_setup::auto_advance_one(gs) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(gs);
        if actions.is_empty() {
            TurnEngine::advance_phase(gs);
            continue;
        }
        let action = match gs.current_phase {
            // Both players draw blind; the arena picks uniformly. This is a
            // coin flip, not a decision, so the net has nothing to say.
            Phase::RockPaperScissors => actions[rng.range(actions.len())].clone(),
            // The attacker-order pick mirrors `bot_arena` exactly, INCLUDING
            // its LCG consumption: the arena's default (S6) is that the RPS
            // winner takes SECOND, and `choose_first_attacker` draws nothing.
            // Only `ARENA_ATTACKER_ORDER=random` (and the legacy non-winner
            // case) takes a draw. Drawing here unconditionally advanced the
            // LCG by one the arena does not take and could seat a different
            // first attacker for the same (seed, game).
            Phase::ChooseFirstAttacker => {
                let pick = |first: bool| {
                    let want = if first {
                        ActionType::ChooseFirstAttacker
                    } else {
                        ActionType::ChooseSecondAttacker
                    };
                    actions
                        .iter()
                        .find(|a| a.action_type == want)
                        .unwrap_or(&actions[0])
                        .clone()
                };
                match std::env::var("ARENA_ATTACKER_ORDER").unwrap_or_default().as_str() {
                    "first" | "flip" => pick(true),
                    "second" => pick(false),
                    "random" => actions[rng.range(actions.len())].clone(),
                    "legacy" => {
                        let p1_acts = decider(gs) == 0;
                        let won_rps = gs.rps_winner == Some(if p1_acts { 1 } else { 2 });
                        if won_rps {
                            pick(false)
                        } else {
                            actions[rng.range(actions.len())].clone()
                        }
                    }
                    // The arena's default for every non-Random bot kind.
                    _ => pick(false),
                }
            }
            _ => brain.choose(gs, &actions, decider(gs)),
        };
        last.push(format!("{:?}/{}", gs.current_phase, action.description));
        if last.len() > 8 {
            last.remove(0);
        }
        execute_and_settle(gs, &action)?;
    }
    Err(format!(
        "the policy did not terminate within 20000 steps (phase {:?}, turn {}). \
         Last actions: {}",
        gs.current_phase,
        gs.turn_number,
        last.join(" | ")
    ))
}

fn replay_to(
    gs: &mut GameState,
    seat: u8,
    turn: u8,
    rng: &mut Lcg,
    brain: &Brain,
) -> Result<(), String> {
    let mut seen = 0u8;
    drive(gs, rng, brain, |g| {
        if g.turn_number == turn && g.active_player_index() == seat {
            return true;
        }
        seen = g.turn_number;
        false
    })?;
    if gs.turn_number == turn
        && gs.current_phase == Phase::Main
        && gs.active_player_index() == seat
        && gs.game_result == GameResult::Ongoing
    {
        return Ok(());
    }
    Err(format!(
        "seat {seat} has no Main phase on turn {turn} in this deal — the game \
         reached turn {seen} and ended {:?}. Run with --scan to see which turns \
         are reachable, or try --seat {}.",
        gs.game_result,
        1 - seat
    ))
}

/// One row of `--scan`: every Main phase in the deal, with the score it starts
/// from. This exists because the position you want is a function of the deal,
/// and guessing `--turn` until it stops erroring is not a workflow.
struct MainPoint {
    turn: u8,
    seat: u8,
    cost: i32,
    hand: usize,
    energy: u8,
    lives: usize,
    succ: usize,
    opp_succ: usize,
}

fn scan(
    gs: &mut GameState,
    rng: &mut Lcg,
    brain: &Brain,
) -> Result<Vec<MainPoint>, String> {
    let mut points: Vec<MainPoint> = Vec::new();
    drive(gs, rng, brain, |g| {
        let me = g.active_player_index();
        // One row per Main PHASE, not per decision: the hook fires on every
        // decision inside the phase, and recording each of them listed the same
        // phase five times with a different board.
        if points
            .last()
            .is_some_and(|p| p.turn == g.turn_number && p.seat == me)
        {
            return false;
        }
        let db: &CardDatabase = &g.card_database;
        let p = g.seat_player(me);
        points.push(MainPoint {
            turn: g.turn_number,
            seat: me,
            cost: v8_model::stage_cost(g, me, db),
            hand: p.hand.cards.len(),
            energy: p.energy_zone.active_count(),
            lives: v8_model::lives_in_hand(p, db),
            succ: p.success_live_card_zone.cards.len(),
            opp_succ: g.seat_player(1 - me).success_live_card_zone.cards.len(),
        });
        false
    })?;
    Ok(points)
}


// ── enumerating the plays ───────────────────────────────────────────────────

/// Identity of a PLAY, as opposed to an offer.
///
/// The engine emits one offer per physical card, so a hand holding two copies of
/// a member produces two `PlayMemberToStage` actions with the same description,
/// the same card number and the same effect. They are the same move, and
/// branching on both doubled the table with rows the reader could not tell
/// apart. `card_id` is deliberately NOT part of the key for the same reason:
/// two copies of one card number are interchangeable, so they are one play.
///
/// Everything that can make two offers of the same card genuinely different —
/// which area, whether the baton cost was taken, which ability — IS in the key.
fn play_key(a: &Action) -> String {
    let p = a.parameters.as_ref();
    format!(
        "{:?}|{}|{}|{}|{:?}|{:?}",
        a.action_type,
        a.description,
        p.and_then(|x| x.card_no.as_deref()).unwrap_or(""),
        p.and_then(|x| x.stage_area.as_deref()).unwrap_or(""),
        p.and_then(|x| x.use_baton_touch),
        p.and_then(|x| x.ability_index),
    )
}

/// The distinct plays at a node, keeping the first offer of each.
fn distinct_plays(actions: &[Action]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    actions
        .iter()
        .enumerate()
        .filter(|(_, a)| seen.insert(play_key(a)))
        .map(|(i, _)| i)
        .collect()
}

/// The plays worth showing at one node: v7's own ranking, truncated to
/// `branch`, with `Pass` never pruned. `branch == 0` keeps every distinct play.
///
/// `Pass` is not a courtesy row. It is the baseline every other line is read
/// against — a play that only looks good because it is compared to other plays
/// is the failure mode this whole tool exists to avoid.
fn ranked(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    branch: usize,
    brain: &Brain,
) -> Vec<usize> {
    let plays = distinct_plays(actions);
    let keep = if branch == 0 {
        plays.len()
    } else {
        branch.min(plays.len())
    };
    if gs.has_pending_choice() {
        return plays.into_iter().take(keep).collect();
    }
    let (logits, _) = brain.score(gs, actions, me);
    if logits.len() != actions.len() {
        return plays.into_iter().take(keep).collect();
    }
    let mut order = plays;
    order.sort_by(|&a, &b| {
        logits[b]
            .partial_cmp(&logits[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| actions[a].description.cmp(&actions[b].description))
    });
    order.truncate(keep);
    if let Some(pass) = actions.iter().position(|a| a.action_type == ActionType::Pass) {
        if !order.contains(&pass) {
            order.push(pass);
        }
    }
    order
}

/// Every scripted play sequence up to `depth` of my own plays.
///
/// `depth` counts PLAYS, not decisions. A pending ability choice is part of the
/// action that opened it — the same `PlayMemberToStage` produces a different
/// `ChoiceSelect` depending on state — so choices are resolved by v7 here and
/// in [`resolve`], and are deliberately NOT part of the prefix. Counting them
/// as plays made `--depth 2` mean "one play and the discard it triggered", and
/// put a `ChoiceSelect` in the prefix where `resolve` could not legally replay
/// it.
fn grow(
    gs: &GameState,
    me: u8,
    branch: usize,
    depth: usize,
    plays_done: usize,
    prefix: &mut Vec<Action>,
    out: &mut Vec<Vec<Action>>,
    brain: &Brain,
) {
    let mine_to_act = gs.current_phase == Phase::Main
        && gs.game_result == GameResult::Ongoing
        && decider(gs) == me;
    if !mine_to_act || plays_done >= depth {
        out.push(prefix.clone());
        return;
    }
    let actions = game_setup::generate_possible_actions(gs);
    if actions.is_empty() {
        out.push(prefix.clone());
        return;
    }
    if gs.has_pending_choice() {
        // Not a play: resolve it the way the line will, and keep going without
        // spending depth.
        let a = brain.choose(gs, &actions, me);
        let mut next = gs.clone();
        if execute_and_settle(&mut next, &a).is_err() {
            out.push(prefix.clone());
            return;
        }
        grow(&next, me, branch, depth, plays_done, prefix, out, brain);
        return;
    }
    for i in ranked(gs, &actions, me, branch, brain) {
        let mut next = gs.clone();
        if execute_and_settle(&mut next, &actions[i]).is_err() {
            continue;
        }
        prefix.push(actions[i].clone());
        grow(&next, me, branch, depth, plays_done + 1, prefix, out, brain);
        prefix.pop();
    }
}

// ── resolving one line to the end of the turn ───────────────────────────────

/// What the live-set window looks like, in the net's currency plus engine facts.
///
/// This used to be `v8_live`'s `Candidate` (`p_pass`, `p_place`, `opp_place`),
/// which meant the report mixed two models: rows were scored by the network but
/// their columns were v8's. The value column is now the same network's own
/// `evaluate_state_value` for the same position, and the two remaining numbers
/// are engine computations rather than any model's opinion.
#[derive(Clone, Default)]
struct Check {
    /// The net's value estimate for the position at the live-set window.
    value: f32,
    /// Hearts the board supplies at the check (`stats_pipeline::stage_hearts`).
    hearts: i32,
    /// Printed score of the live being played.
    live: i32,
}

struct Line {
    /// The plays you chose — the scripted prefix, nothing else.
    script: Vec<String>,
    /// Every Main action the line took, including v7's continuation. When this
    /// is the same across rows, v7's greedy tail converged and the difference
    /// between the rows is in the resources left behind, not in the board.
    plays_all: Vec<String>,
    check: Option<Check>,
    succ_before: usize,
    succ_after: usize,
    cost: i32,
    hand: usize,
    energy: u8,
    lives: usize,
    end: String,
    /// The network's value for the position at the end of the line, from `me`'s
    /// side. This is the payoff the matrix solve consumes.
    value_end: f32,
    /// True when the line ran out of the step ceiling rather than reaching the
    /// turn's end. Reported, never silently absorbed.
    truncated: bool,
}

/// Ask `v8_live` what the best set from here is, and what check it buys.
fn snapshot(gs: &GameState, me: u8, brain: &Brain) -> Check {
    let db: &CardDatabase = &gs.card_database;
    let hearts = rabuka_engine::core::stats_pipeline::stage_hearts(
        &gs.seat_player(me).stage.stage,
        db,
        &gs.mods.heart_override,
        &gs.mods.heart_copy,
        &gs.mods.heart_color_multiplier,
        &gs.mods.heart_modifiers,
    )
    .hearts
    .values()
    .map(|v| i32::from(*v))
    .sum();
    Check {
        value: brain.value(gs, me),
        hearts,
        live: gs
            .seat_player(me)
            .live_card_zone
            .cards
            .first()
            .and_then(|&cid| db.get_card(cid))
            .map(|c| i32::from(c.score.unwrap_or(0)))
            .unwrap_or(0),
    }
}

/// Play the scripted prefix, then let the network finish the Main phase, then
/// resolve the rest of the turn with the opponent doing nothing.
///
/// The live-set window is not special any more. It used to be handed to
/// `v8_live` and replayed through `enact_set`; now the network picks the set
/// from the same action list as everything else, which is the only way the
/// table can be said to describe one policy end to end.
fn resolve(base: &GameState, script: &[Action], me: u8, brain: &Brain) -> Line {
    resolve_vs(base, script, &[], me, 1, brain)
}

/// The same, but the opponent is allowed to act: `opp_script` is consumed at
/// the opponent's first Main decisions, and after it runs out they follow the
/// network like everyone else. This is what makes a payoff matrix possible —
/// with a passive opponent every row is a ceiling and no cell depends on what
/// they do.
fn resolve_vs(
    base: &GameState,
    script: &[Action],
    opp_script: &[Action],
    me: u8,
    horizon: u8,
    brain: &Brain,
) -> Line {
    let mut gs = base.clone();
    let start_turn = gs.turn_number;
    let succ_before = gs.seat_player(me).success_live_card_zone.cards.len();
    let mut plays: Vec<String> = Vec::new();
    let mut check: Option<Check> = None;
    let mut steps = 0usize;
    let mut idx = 0usize;
    let mut opp_idx = 0usize;
    let mut truncated = true;

    while steps < MAX_STEPS {
        steps += 1;
        TurnEngine::check_victory_condition(&mut gs);
        // `horizon` counts TURNS, not phases. It is 1 for the viewer (this turn
        // only) and 2 for the matrix, because turns here are sequential: one
        // player acts per turn number, so the opponent's reply to our turn is
        // in the NEXT turn. With horizon 1 the reply is unreachable and every
        // cell of the payoff matrix comes out identical.
        if gs.game_result != GameResult::Ongoing
            || gs.turn_number >= start_turn.saturating_add(horizon)
        {
            break;
        }
        if game_setup::auto_advance_one(&mut gs) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(&gs);
        if actions.is_empty() {
            TurnEngine::advance_phase(&mut gs);
            continue;
        }
        let mine = decider(&gs) == me;
        let live_window = game_setup::is_live_card_set_phase(&gs);
        // Read the check before a single card is committed: this is the state
        // the live-set phase actually faces.
        if mine && live_window && check.is_none() {
            check = Some(snapshot(&gs, me, brain));
        }
        let action = if !mine {
            // The opponent's scripted response, if the matrix gave them one.
            if gs.current_phase == Phase::Main
                && !gs.has_pending_choice()
                && opp_idx < opp_script.len()
            {
                let a = opp_script[opp_idx].clone();
                opp_idx += 1;
                a
            } else {
                brain.choose(&gs, &actions, decider(&gs))
            }
        } else if gs.current_phase == Phase::Main {
            let a = if gs.has_pending_choice() {
                // Part of the play that opened it, not a play of its own.
                brain.choose(&gs, &actions, me)
            } else if idx < script.len() {
                let a = script[idx].clone();
                idx += 1;
                plays.push(a.description.clone());
                a
            } else {
                let a = brain.choose(&gs, &actions, me);
                plays.push(a.description.clone());
                a
            };
            a
        } else {
            // Live set, mulligan, and any other non-Main window: the network
            // decides, because the network is the policy under study.
            brain.choose(&gs, &actions, me)
        };
        if execute_and_settle(&mut gs, &action).is_err() {
            break;
        }
    }
    if gs.turn_number >= start_turn.saturating_add(horizon)
        || gs.game_result != GameResult::Ongoing
    {
        truncated = false;
    }
    if std::env::var_os("TURN_TREE_DEBUG").is_some() {
        let p = gs.seat_player(me);
        if let Some(c) = &check {
            eprintln!(
                "DBG hearts={} live={} value={:+.4} succ={}->{} wait={}",
                c.hearts,
                c.live,
                c.value,
                succ_before,
                p.success_live_card_zone.cards.len(),
                p.waitroom.cards.len(),
            );
        }
    }

    let db: &CardDatabase = &gs.card_database;
    let p = gs.seat_player(me);
    let end = if gs.game_result != GameResult::Ongoing {
        match classify_winner(&gs) {
            GameOutcome::P1Win => if me == 0 { "WIN" } else { "LOSS" },
            GameOutcome::P2Win => if me == 1 { "WIN" } else { "LOSS" },
            _ => "DRAW",
        }
        .to_string()
    } else {
        format!("T{}", gs.turn_number)
    };
    if std::env::var_os("TT_DEBUG").is_some() && !opp_script.is_empty() {
        eprintln!(
            "DBG opp_script consumed {}/{}  end turn {} (start {})  opp succ {}  me succ {}",
            opp_idx,
            opp_script.len(),
            gs.turn_number,
            start_turn,
            gs.seat_player(1 - me).success_live_card_zone.cards.len(),
            gs.seat_player(me).success_live_card_zone.cards.len(),
        );
    }
    let value_end = brain.value(&gs, me);
    Line {
        script: script.iter().map(|a| a.description.clone()).collect(),
        plays_all: plays,
        check,
        succ_before,
        succ_after: p.success_live_card_zone.cards.len(),
        cost: v8_model::stage_cost(&gs, me, db),
        hand: p.hand.cards.len(),
        energy: p.energy_zone.active_count(),
        lives: v8_model::lives_in_hand(p, db),
        end,
        value_end,
        truncated,
    }
}

// ── reporting ───────────────────────────────────────────────────────────────

fn stage_row(gs: &GameState, me: u8) -> String {
    let db: &CardDatabase = &gs.card_database;
    let p = gs.seat_player(me);
    let slots: Vec<String> = p
        .stage
        .stage
        .iter()
        .map(|&cid| {
            if cid < 0 {
                "--".to_string()
            } else {
                db.get_card(cid)
                    .map(|c| c.card_no.to_string())
                    .unwrap_or_else(|| "??".to_string())
            }
        })
        .collect();
    format!("[{}]", slots.join(" "))
}

fn position_text(gs: &GameState, me: u8) -> String {
    let db: &CardDatabase = &gs.card_database;
    let mut out = String::new();
    for seat in [me, 1 - me] {
        let p = gs.seat_player(seat);
        let tag = if seat == me { "ME " } else { "OPP" };
        let _ = writeln!(
            out,
            "  {tag} {}  stage {}  cost {:<2} blades {:<2} hearts {:<2}  hand {:<2} ({:<2} lives)  \
             energy {:<2}  zone {} succ {}",
            if seat == 0 { "P1" } else { "P2" },
            stage_row(gs, seat),
            v8_model::stage_cost(gs, seat, db),
            v8_model::active_blades(gs, seat, db),
            v8_model::supply_hearts(gs, seat, db),
            p.hand.cards.len(),
            v8_model::lives_in_hand(p, db),
            p.energy_zone.active_count(),
            p.live_card_zone.cards.len(),
            p.success_live_card_zone.cards.len(),
        );
    }
    out
}

/// Columns are padded by DISPLAY width, not char count. The play descriptions
/// are Japanese card names, so `{:<46}` on a `String` aligns nothing: every CJK
/// glyph is two terminal cells and one `char`. The first version of this table
/// was a staircase.
fn is_wide(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF)
}

fn disp_width(s: &str) -> usize {
    s.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

/// Truncate to `width` display cells, marking the cut.
fn clip(s: &str, width: usize) -> String {
    if disp_width(s) <= width {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for c in s.chars() {
        let w = if is_wide(c) { 2 } else { 1 };
        if used + w > width.saturating_sub(1) {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

fn pad(s: &str, width: usize) -> String {
    let w = disp_width(s);
    format!("{s}{}", " ".repeat(width.saturating_sub(w)))
}

fn text_report(
    opts: &Opts,
    position: &GameState,
    legal: usize,
    lines: &[Line],
    best: Option<usize>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "turn_tree  seed {} game {} turn {} seat P{}\n\
         deck \"{}\"  branch {}  depth {}  {}\n",
        opts.seed,
        opts.game,
        opts.turn,
        opts.seat + 1,
        opts.deck,
        opts.branch,
        opts.depth,
        if opts.omniscient {
            "OMNISCIENT (reads the opponent's hand)"
        } else {
            "public opponent model"
        },
    );
    let _ = writeln!(
        out,
        "POSITION  turn {}, {}, P{} to act",
        position.turn_number,
        position.current_phase,
        position.active_player_index() + 1
    );
    out.push_str(&position_text(position, opts.seat));
    let _ = writeln!(
        out,
        "\n{} distinct plays at this node; {} line(s) shown ({} play(s) deep, {} kept per node)",
        legal,
        lines.len(),
        opts.depth,
        if opts.branch == 0 {
            "all".to_string()
        } else {
            opts.branch.to_string()
        },
    );
    let _ = writeln!(
        out,
        "\nPLAYS  (your play, then the network finishes the Main phase; opponent passes every window)\n"
    );
    let _ = writeln!(
        out,
        "  #  {} {:>2} {:>6} {:>4} {:>6} {:>3} {:>6} {:>4} {:>3} {:>2} {:>5}  {}",
        pad("play", 42),
        "n",
        "hearts",
        "live",
        "succ",
        "hit",
        "value",
        "cost",
        "hand",
        "en",
        "lives",
        "end"
    );
    for (i, line) in lines.iter().enumerate() {
        let play = clip(&line.script.join(" → "), 42);
        let mark = if Some(i) == best { "★" } else { " " };
        let placed = line.succ_after > line.succ_before;
        let (hearts, live, val) = match &line.check {
            Some(c) => (
                c.hearts.to_string(),
                c.live.to_string(),
                format!("{:+.3}", c.value),
            ),
            None => ("—".into(), "—".into(), "—".into()),
        };
        let _ = writeln!(
            out,
            "{mark} {:>2}  {} {:>2} {:>6} {:>4} {:>6} {:>3} {:>6} {:>4} {:>3} {:>2} {:>5}  {}",
            i + 1,
            pad(&play, 42),
            line.plays_all.len(),
            hearts,
            live,
            format!("{}→{}", line.succ_before, line.succ_after),
            if placed { "yes" } else { "no" },
            val,
            line.cost,
            line.hand,
            line.energy,
            line.lives,
            if line.truncated {
                format!("{}!", line.end)
            } else {
                line.end.clone()
            },
        );
    }
    if opts.lines {
        let _ = writeln!(out, "\nfull line per row (the play, then the network's continuation):");
        for (i, line) in lines.iter().enumerate() {
            let _ = writeln!(out, "  {:>2}  {}", i + 1, line.plays_all.join("  →  "));
        }
    }
    if let Some(b) = best {
        if let Some(c) = &lines[b].check {
            let _ = writeln!(
                out,
                "\n★ best by value: hearts {} · live {} · net value {:+.3}",
                c.hearts, c.live, c.value,
            );
        }
    } else if lines.iter().any(|l| l.check.is_some()) {
        let _ = writeln!(
            out,
            "\nno single best: every line prices at the same value, so the network does not \
             separate them. Read the engine columns — `hit` and the resources left behind."
        );
    }
    if lines.iter().any(|l| l.truncated) {
        let _ = writeln!(
            out,
            "\n! a line ended at the {MAX_STEPS}-step ceiling instead of the turn rollover; \
             its end column is a mid-turn state, not a resolved turn."
        );
    }
    let _ = writeln!(
        out,
        "\nhearts = hearts the board supplies at the check · live = printed score of the live played \
         · n = Main actions the line took\n\
         succ = success zone before→after and hit = whether it moved, both read from the engine\n\
         value = the NETWORK'S OWN estimate for the position at the live-set window, on the \
         same network that plays the line. Nothing in this table comes from v7 or v8.\n\
         The opponent does nothing here, so every line is a CEILING, not a win rate."
    );
    out
}

fn html_report(
    opts: &Opts,
    position: &GameState,
    legal: usize,
    lines: &[Line],
    best: Option<usize>,
) -> String {
    // When the solver commits the same set on every line the column is seven
    // copies of one string, so it moves into the header. It stays a column only
    let mut rows = String::new();
    for (i, line) in lines.iter().enumerate() {
        let is_best = Some(i) == best;
        let placed = line.succ_after > line.succ_before;
        let (hearts, live, val) = match &line.check {
            Some(c) => (
                c.hearts.to_string(),
                c.live.to_string(),
                format!("{:+.3}", c.value),
            ),
            None => ("—".into(), "—".into(), "—".into()),
        };
        let _ = write!(
            rows,
            "<tr class=\"{cls}\"><td class=\"n\">{n}{star}</td><td class=\"play\">{play}</td>\
             <td class=\"num\">{hearts}</td><td class=\"num\">{live}</td>\
             <td class=\"num\">{sb}→{sa}</td><td class=\"hit {hitcls}\">{hit}</td>\
             <td class=\"num strong\">{val}</td><td class=\"num\">{plays}</td>\
             <td class=\"num\">{cost}</td><td class=\"num\">{hand}</td><td class=\"num\">{en}</td>\
             <td class=\"num\">{lives}</td><td class=\"end\">{end}</td></tr>",
            cls = if is_best { "best" } else { "" },
            n = i + 1,
            star = if is_best { " ★" } else { "" },
            play = html_escape(&line.script.join(" → ")),
            sb = line.succ_before,
            sa = line.succ_after,
            hit = if placed { "yes" } else { "no" },
            hitcls = if placed { "ok" } else { "bad" },
            plays = line.plays_all.len(),
            cost = line.cost,
            hand = line.hand,
            en = line.energy,
            lives = line.lives,
            end = if line.truncated {
                format!("{}!", line.end)
            } else {
                line.end.clone()
            },
        );
    }
    let set_head = String::new();
    let set_note = String::new();
    let lines_block = if opts.lines {
        let mut block = String::from(
            "<h2>Full line per row</h2><div class=\"lines\">",
        );
        for (i, line) in lines.iter().enumerate() {
            let steps: Vec<String> = line
                .plays_all
                .iter()
                .map(|p| format!("<span class=\"step\">{}</span>", html_escape(p)))
                .collect();
            let _ = write!(
                block,
                "<div class=\"line\"><span class=\"ln\">{}</span>{}</div>",
                i + 1,
                steps.join("<span class=\"arrow\">→</span>")
            );
        }
        block.push_str("</div>");
        block
    } else {
        String::new()
    };
    let mut pos = String::new();
    for seat in [opts.seat, 1 - opts.seat] {
        let p = position.seat_player(seat);
        let db: &CardDatabase = &position.card_database;
        let _ = write!(
            pos,
            "<div class=\"seat\"><div class=\"who\">{} <span class=\"tag\">{}</span></div>\
             <div class=\"stat\"><b>{}</b> stage</div>\
             <div class=\"stat\"><b>{}</b> cost</div>\
             <div class=\"stat\"><b>{}</b> blades</div>\
             <div class=\"stat\"><b>{}</b> hearts</div>\
             <div class=\"stat\"><b>{}</b> hand</div>\
             <div class=\"stat\"><b>{}</b> lives</div>\
             <div class=\"stat\"><b>{}</b> energy</div>\
             <div class=\"stat\"><b>{}</b> success</div></div>",
            if seat == 0 { "P1" } else { "P2" },
            if seat == opts.seat { "me" } else { "opponent" },
            html_escape(&stage_row(position, seat)),
            v8_model::stage_cost(position, seat, db),
            v8_model::active_blades(position, seat, db),
            v8_model::supply_hearts(position, seat, db),
            p.hand.cards.len(),
            v8_model::lives_in_hand(p, db),
            p.energy_zone.active_count(),
            p.success_live_card_zone.cards.len(),
        );
    }
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>turn_tree — seed {seed} game {game} turn {turn}</title>
<style>
:root {{ color-scheme: light; }}
* {{ box-sizing: border-box; }}
body {{ margin: 0; padding: 28px 32px 48px; background: #f7f7f8; color: #17181a;
  font: 14px/1.5 -apple-system, "Segoe UI", Roboto, "Helvetica Neue", sans-serif; }}
h1 {{ font-size: 19px; margin: 0 0 4px; letter-spacing: -0.01em; }}
.sub {{ color: #6b6f76; font-size: 12.5px; margin-bottom: 20px; }}
.sub code {{ background: #ececee; padding: 1px 5px; border-radius: 4px; }}
h2 {{ font-size: 12px; text-transform: uppercase; letter-spacing: 0.08em; color: #7a7f87;
  margin: 26px 0 10px; font-weight: 600; }}
.seats {{ display: flex; gap: 12px; flex-wrap: wrap; }}
.seat {{ flex: 1 1 380px; background: #fff; border: 1px solid #e3e4e7; border-radius: 10px;
  padding: 12px 14px; display: flex; flex-wrap: wrap; gap: 4px 16px; align-items: baseline; }}
.who {{ flex: 0 0 100%; font-weight: 600; font-size: 14px; margin-bottom: 4px; }}
.tag {{ font-weight: 400; font-size: 11px; color: #7a7f87; text-transform: uppercase;
  letter-spacing: 0.06em; }}
.stat {{ font-size: 12.5px; color: #55595f; }}
.stat b {{ color: #17181a; font-variant-numeric: tabular-nums; }}
table {{ width: 100%; border-collapse: separate; border-spacing: 0; background: #fff;
  border: 1px solid #e3e4e7; border-radius: 10px; overflow: hidden; font-size: 13px; }}
th {{ text-align: right; font-size: 10.5px; text-transform: uppercase; letter-spacing: 0.07em;
  color: #7a7f87; font-weight: 600; padding: 9px 8px; background: #fafafb;
  border-bottom: 1px solid #e3e4e7; white-space: nowrap; }}
th.l, td.play, td.set {{ text-align: left; }}
td {{ padding: 8px; border-bottom: 1px solid #f0f0f2; vertical-align: top; }}
tr:last-child td {{ border-bottom: 0; }}
td.num {{ text-align: right; font-variant-numeric: tabular-nums; color: #3a3d42; white-space: nowrap; }}
td.n {{ text-align: right; color: #9a9ea5; font-variant-numeric: tabular-nums; width: 34px; }}
td.play {{ font-weight: 500; max-width: 460px; }}
td.set {{ color: #6b6f76; font-size: 12px; white-space: nowrap; }}
td.strong {{ font-weight: 600; color: #17181a; }}
td.hit {{ text-align: center; font-size: 11.5px; font-weight: 600; }}
td.hit.ok {{ color: #1f7a4d; }}
td.hit.bad {{ color: #b03030; }}
.bad {{ color: #b03030; font-weight: 600; }}
td.end {{ text-align: right; font-size: 12px; color: #6b6f76; }}
tr.best td {{ background: #fff8e8; }}
tr.best td.n {{ color: #b07800; font-weight: 700; }}
.lines {{ margin-top: 4px; }}
.line {{ display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px;
  padding: 7px 10px; border-bottom: 1px solid #f0f0f2; font-size: 12.5px; }}
.line:last-child {{ border-bottom: 0; }}
.line {{ background: #fff; }}
.lines {{ border: 1px solid #e3e4e7; border-radius: 10px; overflow: hidden; }}
.ln {{ flex: 0 0 22px; text-align: right; color: #9a9ea5;
  font-variant-numeric: tabular-nums; }}
.step {{ color: #3a3d42; }}
.arrow {{ color: #b9bdc4; }}
.note {{ margin-top: 18px; color: #6b6f76; font-size: 12px; line-height: 1.7; }}
.note b {{ color: #3a3d42; }}
</style></head><body>
<h1>Possible plays, turn {turn}</h1>
<div class="sub">seed <code>{seed}</code> · game <code>{game}</code> · seat <b>P{seat}</b> ·
{opp_mode} · {legal} distinct plays at this node, {shown} line(s) shown · {depth} play(s) deep · {branch} kept per node</div>
<div class="seats">{pos}</div>
<h2>Plays</h2>
{set_note}
<table><thead><tr>
<th class="l">#</th><th class="l">play</th>{set_head}
<th>hearts</th><th>live</th><th>succ</th><th>hit</th><th>value</th>
<th>n</th><th>cost</th><th>hand</th><th>en</th><th>lives</th><th>end</th>
</tr></thead><tbody>{rows}</tbody></table>
{lines_block}
<div class="note">
Each row is the play, then <b>the network</b> finishes the Main phase, commits the live set and
resolves the turn.<br>
<b>The opponent does nothing</b> — they pass every Main phase and commit no live cards. Every
row is therefore a ceiling for that line, not a win rate.<br>
<b>hearts</b> hearts the board supplies at the check · <b>live</b> printed score of the live played ·
<b>succ</b> success zone before→after and <b>hit</b> whether it moved, both read from the engine ·
<b>n</b> Main actions the line took.<br>
<b>value</b> is the network's own estimate for the position, from the same network that
plays the line. Where <b>hit</b> is <span class="bad">no</span> the board did not clear — that gap
is a finding, not a rounding error, and it is why the engine columns sit to the left of the model
ones.
</div>
</body></html>"#,
        seed = opts.seed,
        game = opts.game,
        turn = opts.turn,
        seat = opts.seat + 1,
        opp_mode = if opts.omniscient {
            "omniscient pricing (reads the opponent's hand)"
        } else {
            "public opponent model"
        },
        branch = if opts.branch == 0 { "all".to_string() } else { opts.branch.to_string() },
        depth = opts.depth,
        legal = legal,
        shown = lines.len(),
        pos = pos,
        set_head = set_head,
        set_note = set_note,
        rows = rows,
        lines_block = lines_block,
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ── audit ───────────────────────────────────────────────────────────────────

/// Same deal as `bot_arena --seed S --games G`: the engine seed and the arena
/// LCG both come from `(seed, game)`.
fn deal_seeds(base: u32, game: u32) -> (u32, Lcg) {
    let mixed = splitmix64(
        (u64::from(base) << 32) ^ u64::from(game).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let engine = (mixed % u64::from(u32::MAX)) as u32 + 1;
    (engine, Lcg(0x5EED_1234_ABCD_0001 ^ u64::from(engine)))
}

/// One position's verdict: what v7 plays, and whether anything better was on
/// the table.
struct Miss {
    game: u32,
    turn: u8,
    seat: u8,
    /// What the policy actually plays (its own argmax, which is row 0).
    played: String,
    /// A play that places where v7's does not.
    better: String,
    plays: usize,
    score: String,
    /// Which of the four ways it went wrong — see `miss_kind`.
    kind: Kind,
}

/// A miss is only actionable if you know what shape it has. "v7 passed when a
/// placement was available" and "v7 played the right member into the wrong
/// area" are different bugs with different fixes, and the strings alone do not
/// tell you which one you are looking at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// v7 ended the Main phase with a placement still on the table.
    Passed,
    /// v7 did not use an ability that would have produced a placement.
    Ability,
    /// The same character into the same area, but a different printing of her.
    /// Prints differ in cost and in text, so this is a real choice — it is just
    /// not the choice v7 thought it was making.
    Print,
    /// Same character, different area — the card was right, the slot was not.
    Slot,
    /// A different character entirely.
    Member,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Passed => "passed",
            Kind::Ability => "ability",
            Kind::Print => "print",
            Kind::Slot => "slot",
            Kind::Member => "member",
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Kind::Passed => "passed with a placement available",
            Kind::Ability => "unused ability would have placed",
            Kind::Print => "right character, worse printing",
            Kind::Slot => "right character, wrong area",
            Kind::Member => "different character",
        }
    }

    const ALL: [Kind; 5] = [
        Kind::Passed,
        Kind::Ability,
        Kind::Print,
        Kind::Slot,
        Kind::Member,
    ];
}

/// The character, printing and area an action plays, if it plays one. Free
/// functions rather than closures because the closure form cannot express the
/// borrow.
fn card_no_of(a: Option<&Action>) -> Option<String> {
    a.and_then(|x| x.parameters.as_ref())
        .and_then(|p| p.card_no.clone())
}

/// The character name, which is what "the same card" means to a player — one
/// character has several printings and the engine gives each its own `card_no`.
fn card_name_of(a: Option<&Action>) -> Option<String> {
    a.and_then(|x| x.parameters.as_ref())
        .and_then(|p| p.card_name.clone())
}

fn area_of(a: Option<&Action>) -> Option<String> {
    a.and_then(|x| x.parameters.as_ref())
        .and_then(|p| p.stage_area.clone())
}

/// Classify a miss from the two prefixes rather than from their rendered text,
/// because the text is a description and the `Action` is the thing.
fn miss_kind(v7: Option<&Action>, alt: Option<&Action>) -> Kind {
    match v7.map(|a| a.action_type) {
        Some(ActionType::Pass) | None => Kind::Passed,
        Some(ActionType::UseAbility) => Kind::Ability,
        _ => {
            let mine = card_name_of(v7);
            if mine.is_none() || mine != card_name_of(alt) {
                Kind::Member
            } else if area_of(v7) != area_of(alt) {
                Kind::Slot
            } else {
                Kind::Print
            }
        }
    }
}

#[derive(Default)]
struct Audit {
    positions: usize,
    plays: usize,
    max_plays: usize,
    policy_placed: usize,
    any_placed: usize,
    policy_value_best: usize,
    value_tied: usize,
    misses: Vec<Miss>,
}

// ── one-turn simultaneous-move search ───────────────────────────────────────

/// A K x K payoff table and the mixed strategy regret matching finds on it.
///
/// This is the shape the VGC self-play bot uses (mikumiku37, Smogon 2026):
/// look **one turn** ahead, treat it as a simultaneous-move game, and solve the
/// matrix instead of growing a tree. Their argument applies here with more
/// force, because §6 measured that this game's turn is only ~4,000 states — so
/// depth is cheap and the thing that actually matters is that the opponent
/// gets to answer.
///
/// Why not a deep tree: a deep tree prices our plays against an opponent who
/// does nothing, which is what the old `resolve` did. Every row was a ceiling
/// and the argmax was the argmax of a fantasy. A matrix makes the payoff
/// depend on their reply, which is the only way a value can be negative.
struct Matrix {
    our_plays: Vec<Action>,
    their_plays: Vec<Action>,
    /// `payoff[i][j]` = our network value at the end of the turn when we play
    /// `i` and they play `j`.
    payoff: Vec<Vec<f32>>,
    /// Regret-matching solution: probability of each of our plays.
    mixed: Vec<f32>,
    /// Worst case over their replies for each of our plays.
    worst: Vec<f32>,
    /// Expected value of each of our plays against the solved mix.
    expected: Vec<f32>,
    /// Value of the solved mix under their best response (the game's value).
    game_value: f32,
    /// Our plays whose payoff is identical under every reply — the matrix
    /// cannot separate them, so neither can the solve.
    flat: Vec<usize>,
}

/// Regret matching on a zero-sum matrix, averaged over `iters` iterations.
///
/// Plain CFR over the normal form, which for a 2-player zero-sum matrix game
/// converges to a Nash equilibrium of the one-turn game. The average strategy
/// is what is returned; the last iterate is not an equilibrium and using it is
/// a classic way to get a policy that looks unstable for no visible reason.
fn regret_matching(payoff: &[Vec<f32>], iters: usize) -> (Vec<f32>, Vec<f32>) {
    let k = payoff.len();
    if k == 0 {
        return (Vec::new(), Vec::new());
    }
    let m = payoff[0].len();
    let mut reg_row = vec![0.0f32; k];
    let mut reg_col = vec![0.0f32; m];
    let mut avg_row = vec![0.0f32; k];
    let mut avg_col = vec![0.0f32; m];

    let strategy = |reg: &[f32]| -> Vec<f32> {
        let positive: Vec<f32> = reg.iter().map(|r| r.max(0.0)).collect();
        let sum: f32 = positive.iter().sum();
        if sum > 0.0 {
            positive.iter().map(|p| p / sum).collect()
        } else {
            vec![1.0 / reg.len() as f32; reg.len()]
        }
    };

    for _ in 0..iters {
        let sr = strategy(&reg_row);
        let sc = strategy(&reg_col);
        // Our value of each pure play against their mix.
        let util_row: Vec<f32> = (0..k)
            .map(|i| (0..m).map(|j| sr[i] * 0.0 + payoff[i][j] * sc[j]).sum())
            .collect();
        // Their value of each pure reply against our mix, in THEIR currency
        // (negated, because the game is zero-sum).
        let util_col: Vec<f32> = (0..m)
            .map(|j| -(0..k).map(|i| payoff[i][j] * sr[i]).sum::<f32>())
            .collect();

        let row_val: f32 = (0..k).map(|i| sr[i] * util_row[i]).sum();
        let col_val: f32 = (0..m).map(|j| sc[j] * util_col[j]).sum();
        for i in 0..k {
            reg_row[i] = (reg_row[i] + util_row[i] - row_val).max(0.0);
        }
        for j in 0..m {
            reg_col[j] = (reg_col[j] + util_col[j] - col_val).max(0.0);
        }
        for i in 0..k {
            avg_row[i] += sr[i];
        }
        for j in 0..m {
            avg_col[j] += sc[j];
        }
    }
    let total: f32 = avg_row.iter().sum();
    let row = if total > 0.0 {
        avg_row.iter().map(|v| v / total).collect()
    } else {
        vec![1.0 / k as f32; k]
    };
    let total: f32 = avg_col.iter().sum();
    let col = if total > 0.0 {
        avg_col.iter().map(|v| v / total).collect()
    } else {
        vec![1.0 / m as f32; m]
    };
    (row, col)
}

/// Our top `k` distinct plays and their top `k` replies, scored against each
/// other. `k = 0` means "every distinct play", which the §6 numbers say is
/// affordable.
fn build_matrix(base: &GameState, me: u8, k: usize, brain: &Brain) -> Option<Matrix> {
    let actions = game_setup::generate_possible_actions(base);
    let our_idx = ranked(base, &actions, me, k, brain);
    let our_plays: Vec<Action> = our_idx.iter().map(|&i| actions[i].clone()).collect();
    if our_plays.is_empty() {
        return None;
    }

    let mut payoff: Vec<Vec<f32>> = Vec::with_capacity(our_plays.len());
    // ONE reply list, read from the position after our FIRST play, and every
    // row is scored against it. A zero-sum matrix game needs the column
    // player's pure strategies to be the same set in every row; reading their
    // replies per row (our play changes their board, so the lists differ)
    // made column `j` a different opponent strategy in each row, and the
    // solved mixture, `worst`, `expected` and game value stopped being the
    // quantities their labels claim.
    let their_plays: Vec<Action> = {
        let mut after = base.clone();
        if execute_and_settle(&mut after, &our_plays[0]).is_err() {
            return None;
        }
        let their_actions = game_setup::generate_possible_actions(&after);
        let their_idx = ranked(&after, &their_actions, 1 - me, k, brain);
        their_idx
            .iter()
            .map(|&j| their_actions[j].clone())
            .collect()
    };
    if their_plays.is_empty() {
        return None;
    }
    for ours in &our_plays {
        let mut after = base.clone();
        if execute_and_settle(&mut after, ours).is_err() {
            // An illegal play still holds a row so `payoff.len()` stays
            // aligned with `our_plays`; 0.0 is the neutral entry.
            payoff.push(vec![0.0; their_plays.len()]);
            continue;
        }
        let row: Vec<f32> = their_plays
            .iter()
            .map(|theirs| {
                // Horizon 2: our turn, then theirs. Horizon 1 would make the
                // reply unreachable and the whole table constant.
                let line = resolve_vs(
                    base,
                    std::slice::from_ref(ours),
                    std::slice::from_ref(theirs),
                    me,
                    2,
                    brain,
                );
                line.value_end
            })
            .collect();
        payoff.push(row);
    }
    let width = their_plays.len();
    if width == 0 || payoff.len() != our_plays.len() {
        return None;
    }

    let (mixed, _their_mix) = regret_matching(&payoff, 400);
    let worst: Vec<f32> = payoff
        .iter()
        .map(|r| r.iter().copied().fold(f32::INFINITY, f32::min))
        .collect();
    let expected: Vec<f32> = (0..payoff.len())
        .map(|i| {
            (0..width)
                .map(|j| payoff[i][j] * _their_mix[j])
                .sum::<f32>()
        })
        .collect();
    // The value of the solved mix against their best reply.
    let game_value = (0..width)
        .map(|j| (0..payoff.len()).map(|i| mixed[i] * payoff[i][j]).sum::<f32>())
        .fold(f32::INFINITY, f32::min);
    let flat = (0..payoff.len())
        .filter(|&i| {
            let first = payoff[i][0];
            payoff[i].iter().all(|&v| (v - first).abs() < 1e-6)
        })
        .collect();

    Some(Matrix {
        our_plays,
        their_plays,
        payoff,
        mixed,
        worst,
        expected,
        game_value,
        flat,
    })
}

/// How big the line space actually is.
///
/// This is the question "is generate-then-rank viable", asked directly. It
/// counts nodes and DISTINCT states at each depth, using [`Brain::key`], so the
/// duplication ratio is the exact fraction of the tree that is one state
/// reached by a different order of the same plays.
#[derive(Default)]
struct TreeStats {
    /// Nodes whose state was new at that depth.
    nodes: Vec<usize>,
    /// Nodes whose state had already been seen at that depth (a transposition).
    dups: Vec<usize>,
    /// Distinct plays per node, summed, for the mean branching factor.
    branch_sum: Vec<usize>,
    branch_n: Vec<usize>,
    max_branch: usize,
    leaves: usize,
    capped: bool,
}

fn measure_tree(gs: &GameState, me: u8, max_depth: usize, cap: usize, brain: &Brain) -> TreeStats {
    let mut stats = TreeStats {
        nodes: vec![0; max_depth + 1],
        dups: vec![0; max_depth + 1],
        branch_sum: vec![0; max_depth + 1],
        branch_n: vec![0; max_depth + 1],
        ..Default::default()
    };
    let mut seen: Vec<std::collections::HashSet<u64>> = vec![Default::default(); max_depth + 1];
    let mut total = 0usize;
    walk_tree(gs, me, 0, max_depth, cap, brain, &mut seen, &mut stats, &mut total);
    stats
}

#[allow(clippy::too_many_arguments)]
fn walk_tree(
    gs: &GameState,
    me: u8,
    depth: usize,
    max_depth: usize,
    cap: usize,
    brain: &Brain,
    seen: &mut Vec<std::collections::HashSet<u64>>,
    stats: &mut TreeStats,
    total: &mut usize,
) {
    if *total >= cap {
        stats.capped = true;
        return;
    }
    *total += 1;
    let key = brain.key(gs);
    if !seen[depth].insert(key) {
        stats.dups[depth] += 1;
        return;
    }
    stats.nodes[depth] += 1;

    let mine_to_act = gs.current_phase == Phase::Main
        && gs.game_result == GameResult::Ongoing
        && decider(gs) == me;
    if !mine_to_act || depth >= max_depth {
        stats.leaves += 1;
        return;
    }
    let actions = game_setup::generate_possible_actions(gs);
    if actions.is_empty() {
        stats.leaves += 1;
        return;
    }
    if gs.has_pending_choice() {
        let a = brain.choose(gs, &actions, me);
        let mut next = gs.clone();
        if execute_and_settle(&mut next, &a).is_err() {
            stats.leaves += 1;
            return;
        }
        walk_tree(&next, me, depth, max_depth, cap, brain, seen, stats, total);
        return;
    }
    let plays = distinct_plays(&actions);
    stats.branch_sum[depth] += plays.len();
    stats.branch_n[depth] += 1;
    stats.max_branch = stats.max_branch.max(plays.len());
    for i in plays {
        let mut next = gs.clone();
        if execute_and_settle(&mut next, &actions[i]).is_err() {
            continue;
        }
        walk_tree(&next, me, depth + 1, max_depth, cap, brain, seen, stats, total);
    }
}

/// The point of the whole exercise: does the table say anything about the bot
/// that a win rate cannot?
///
/// For every Main phase in every game of a deal set, it evaluates the position
/// exactly as the single-position report does and asks two questions:
///
///   1. Did v7's own play place a card? Did any play?
///   2. Was v7's play the best line by the solver's own value?
///
/// A "miss" is a position where v7's play fails to place and a different legal
/// play places. That is not a lost game — the opponent is passive here, so
/// everything is a ceiling — but it is a decision that throws away a placement
/// the board could have had, and it names the action.
fn run_audit(
    opts: &Opts,
    db: &Arc<CardDatabase>,
    t1: &rabuka_engine::deck_builder::Deck,
    t2: &rabuka_engine::deck_builder::Deck,
    brain: &Brain,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    let mut acc = Audit::default();
    for game in 1..=opts.audit {
        let (engine_seed, mut rng) = deal_seeds(opts.seed, game);
        rabuka_engine::rng::seed(engine_seed);
        let mut gs = rabuka_engine::bin_common::deal_default_game(db, t1, t2);
        let mut last: Option<(u8, u8)> = None;
        drive(&mut gs, &mut rng, brain, |g| {
            let me = g.active_player_index();
            let key = (g.turn_number, me);
            // The hook fires on every decision inside the phase; audit the
            // phase once, on entry.
            if last == Some(key) {
                return false;
            }
            last = Some(key);
            // Evaluating the tree consumes the engine RNG (it plays turns).
            // Restore it, or the audited game diverges from the real one and
            // every later position describes a game nobody played.
            let rng_state = rabuka_engine::rng::checkpoint();
            evaluate_position(g, me, game, opts.branch, &mut acc, brain);
            rabuka_engine::rng::restore(rng_state);
            false
        })?;
    }

    println!(
        "turn_tree --audit  seed {}  {} games  deck \"{}\"  branch {}\n",
        opts.seed,
        opts.audit,
        opts.deck,
        if opts.branch == 0 { "all".to_string() } else { opts.branch.to_string() },
    );
    if acc.positions == 0 {
        return Err("no Main phases found".into());
    }
    let pct = |n: usize| 100.0 * n as f64 / acc.positions as f64;
    println!("  Main phases audited              {}", acc.positions);
    println!(
        "  distinct plays per phase         mean {:.1}, max {}",
        acc.plays as f64 / acc.positions as f64,
        acc.max_plays
    );
    println!(
        "  policy's play placed             {:>4}  ({:.1}%)",
        acc.policy_placed,
        pct(acc.policy_placed)
    );
    println!(
        "  some play placed                 {:>4}  ({:.1}%)",
        acc.any_placed,
        pct(acc.any_placed)
    );
    println!(
        "  policy MISSED a placement        {:>4}  ({:.1}%)   <- its play failed, another placed",
        acc.misses.len(),
        pct(acc.misses.len())
    );
    println!(
        "  its play was the value-argmax    {:>4}  ({:.1}%)   ({} tied)",
        acc.policy_value_best,
        pct(acc.policy_value_best),
        acc.value_tied
    );
    if !acc.misses.is_empty() {
        println!("\n  of those misses, by shape:");
        for kind in Kind::ALL {
            let n = acc.misses.iter().filter(|m| m.kind == kind).count();
            if n > 0 {
                println!("    {:<44}{:>3}", kind.describe(), n);
            }
        }
        println!("\nmisses (first 12):");
        for m in acc.misses.iter().take(12) {
            println!(
                "  game {:<3} T{} P{}  {:<6} {} plays  score {}\n      policy played  {}\n      instead    {}",
                m.game,
                m.turn,
                m.seat + 1,
                m.kind.label(),
                m.plays,
                m.score,
                m.played,
                m.better
            );
        }
    }
    println!(
        "\nThe opponent is passive, so a miss is a placement thrown away against a \
         board that does nothing — not a lost game. It is still a decision with a \
         named alternative, which is the thing a win rate cannot give you.\n\
         Elapsed {:.1}s.",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

fn evaluate_position(
    g: &GameState,
    me: u8,
    game: u32,
    branch: usize,
    acc: &mut Audit,
    brain: &Brain,
) {
    let position = g.clone();
    let root = game_setup::generate_possible_actions(&position);
    if root.is_empty() {
        return;
    }
    let legal = distinct_plays(&root).len();
    let mut prefixes = Vec::new();
    grow(&position, me, branch, 1, 0, &mut Vec::new(), &mut prefixes, brain);
    prefixes.retain(|p| !p.is_empty());
    if prefixes.is_empty() {
        return;
    }
    let lines: Vec<Line> = prefixes
        .iter()
        .map(|p| resolve(&position, p, me, brain))
        .collect();
    let placed = |l: &Line| l.succ_after > l.succ_before;

    acc.positions += 1;
    acc.plays += legal;
    acc.max_plays = acc.max_plays.max(legal);
    let policy_placed = placed(&lines[0]);
    let any = lines.iter().any(placed);
    acc.policy_placed += usize::from(policy_placed);
    acc.any_placed += usize::from(any);

    let key = |v: f32| (v * 100.0).round() as i64;
    let max = lines
        .iter()
        .filter_map(|l| l.check.as_ref().map(|c| c.value))
        .fold(f32::NEG_INFINITY, f32::max);
    if let Some(c) = &lines[0].check {
        if key(c.value) == key(max) {
            acc.policy_value_best += 1;
        }
    }
    let tied = lines
        .iter()
        .filter(|l| l.check.as_ref().is_some_and(|c| key(c.value) == key(max)))
        .count();
    acc.value_tied += usize::from(tied > 1);

    if !policy_placed && any {
        let alt_idx = lines.iter().position(placed);
        if let Some(i) = alt_idx {
            let kind = miss_kind(
                prefixes[0].first(),
                prefixes.get(i).and_then(|p| p.first()),
            );
            // `TT_DEBUG=1` dumps the raw action parameters behind a miss, which
            // is how the Print/Slot split was found: the rendered description
            // says "葉月 恋" for both sides and hides that they are two
            // different printings of her.
            if std::env::var("TT_DEBUG").is_ok() {
                let f = |a: Option<&Action>| {
                    format!(
                        "{:?} card_no={:?} area={:?} bt={:?}",
                        a.map(|x| x.action_type),
                        card_no_of(a),
                        area_of(a),
                        a.and_then(|x| x.parameters.as_ref())
                            .and_then(|p| p.use_baton_touch)
                    )
                };
                eprintln!(
                    "MISS game {} T{} P{}\n  v7 {}\n  alt {}",
                    game,
                    position.turn_number,
                    me + 1,
                    f(prefixes[0].first()),
                    f(prefixes.get(i).and_then(|p| p.first()))
                );
            }
            acc.misses.push(Miss {
                game,
                turn: position.turn_number,
                seat: me,
                played: clip(&lines[0].script.join(" → "), 88),
                better: clip(&lines[i].script.join(" → "), 88),
                plays: legal,
                score: format!(
                    "{}/{}",
                    position.seat_player(me).success_live_card_zone.cards.len(),
                    position
                        .seat_player(1 - me)
                        .success_live_card_zone
                        .cards
                        .len()
                ),
                kind,
            });
        }
    }
}

// ── main ────────────────────────────────────────────────────────────────────

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = Opts::parse(&args)?;

    let mut db = fresh_database();
    let n1 = load_deck(&opts.deck);
    let n2 = match &opts.deck2 {
        Some(name) => load_deck(name),
        None => n1.clone(),
    };
    let (t1, t2) = game_setup::build_two_decks(&mut db, &n1, &n2)?;
    let db: Arc<CardDatabase> = db;

    // One network for the whole run: the rollout, the branch ordering and the
    // value column all come from it. Building a second one would let the
    // report describe two different policies.
    let brain = Brain::new(opts.weights.as_deref())?;
    if opts.weights.is_none() {
        eprintln!(
            "WARNING: no --weights given, PolicyNet is randomly initialised. \
             The tree is real; the policy inside it is noise."
        );
    }

    if opts.audit > 0 {
        return run_audit(&opts, &db, &t1, &t2, &brain);
    }

    if opts.matrix > 0 {
        let (engine_seed, mut rng) = deal_seeds(opts.seed, opts.game);
        rabuka_engine::rng::seed(engine_seed);
        let mut gs = rabuka_engine::bin_common::deal_default_game(&db, &t1, &t2);
        replay_to(&mut gs, opts.seat, opts.turn, &mut rng, &brain)?;
        let started = std::time::Instant::now();
        let Some(m) = build_matrix(&gs, opts.seat, opts.matrix, &brain) else {
            return Err("no plays at this position".into());
        };
        let secs = started.elapsed().as_secs_f64();
        println!(
            "turn_tree --matrix  seed {} game {} turn {} seat P{}  deck \"{}\"\n",
            opts.seed, opts.game, opts.turn, opts.seat + 1, opts.deck
        );
        println!(
            "  {} of our plays x {} of their replies = {} cells, solved in {:.2}s\n",
            m.our_plays.len(),
            m.their_plays.len(),
            m.payoff.len() * m.their_plays.len(),
            secs
        );
        println!("  #  prob   worst   expect   play");
        let mut order: Vec<usize> = (0..m.our_plays.len()).collect();
        order.sort_by(|&a, &b| m.mixed[b].partial_cmp(&m.mixed[a]).unwrap_or(std::cmp::Ordering::Equal));
        for &i in &order {
            println!(
                "  {:>2}  {:.3}  {:>6.3}  {:>7.3}   {}",
                i + 1,
                m.mixed[i],
                m.worst[i],
                m.expected[i],
                clip(&m.our_plays[i].description, 56),
            );
        }
        println!(
            "\n  game value (our mix vs their best reply)  {:+.3}",
            m.game_value
        );
        if m.flat.len() == m.payoff.len() {
            println!(
                "  every play has the same payoff against every reply — the matrix cannot \
                 separate them, which means the network's value is flat here, not that the \
                 plays are equal."
            );
        }
        println!(
            "\nprob = the mixed strategy regret matching returns, i.e. what to play when they \
             are allowed to answer. A pure argmax over `expect` is exploitable; the mix is not."
        );
        return Ok(());
    }

    if opts.tree {
        let (engine_seed, mut rng) = deal_seeds(opts.seed, opts.game);
        rabuka_engine::rng::seed(engine_seed);
        let mut gs = rabuka_engine::bin_common::deal_default_game(&db, &t1, &t2);
        replay_to(&mut gs, opts.seat, opts.turn, &mut rng, &brain)?;
        let started = std::time::Instant::now();
        let stats = measure_tree(&gs, opts.seat, opts.depth, opts.tree_cap, &brain);
        let secs = started.elapsed().as_secs_f64();
        println!(
            "turn_tree --tree  seed {} game {} turn {} seat P{}  deck \"{}\"  weights {}\n",
            opts.seed,
            opts.game,
            opts.turn,
            opts.seat + 1,
            opts.deck,
            opts.weights.as_deref().unwrap_or("<random init>"),
        );
        println!(
            "  depth   new states   repeats   ratio   mean plays   max plays"
        );
        for d in 0..=opts.depth {
            let n = stats.nodes.get(d).copied().unwrap_or(0);
            let r = stats.dups.get(d).copied().unwrap_or(0);
            if n + r == 0 {
                continue;
            }
            let ratio = (n + r) as f64 / n.max(1) as f64;
            let mean = stats
                .branch_n
                .get(d)
                .copied()
                .filter(|&x| x > 0)
                .map(|x| stats.branch_sum[d] as f64 / x as f64);
            println!(
                "  {:>5}   {:>10}   {:>7}   {:>5.2}   {:>10}   {:>9}",
                d,
                n,
                r,
                ratio,
                mean.map(|m| format!("{m:.1}")).unwrap_or_else(|| "—".into()),
                if d == 0 { stats.max_branch.to_string() } else { String::new() },
            );
        }
        let total_nodes: usize = stats.nodes.iter().sum();
        let total_dups: usize = stats.dups.iter().sum();
        println!(
            "\n  distinct states reached   {}   ({} nodes visited, {:.2}x duplication)",
            total_nodes,
            total_nodes + total_dups,
            (total_nodes + total_dups) as f64 / total_nodes.max(1) as f64
        );
        println!("  leaves at the frontier    {}", stats.leaves);
        if stats.capped {
            println!("  ! hit the {} node ceiling; the counts above are a lower bound", opts.tree_cap);
        }
        println!("  wall                      {secs:.2}s");
        return Ok(());
    }

    let (engine_seed, mut rng) = deal_seeds(opts.seed, opts.game);
    rabuka_engine::rng::seed(engine_seed);

    let mut gs = rabuka_engine::bin_common::deal_default_game(&db, &t1, &t2);

    if opts.scan {
        let points = scan(&mut gs, &mut rng, &brain)?;
        println!(
            "turn_tree --scan  seed {} game {}  deck \"{}\"\n",
            opts.seed, opts.game, opts.deck
        );
        println!("  T  seat  cost hand en lives  score (me/opp)   explore with");
        for p in &points {
            println!(
                "  {:>2}  P{}   {:>4} {:>4} {:>2} {:>5}  {:>6}/{:<6}    \
                 --turn {} --seat {}",
                p.turn, p.seat + 1, p.cost, p.hand, p.energy, p.lives, p.succ, p.opp_succ,
                p.turn, p.seat
            );
        }
        println!(
            "\n`score` is the success-zone count entering that Main phase. A position at 2-2 \
             with the third placement on the line is decided; one at 0-0 is not."
        );
        return Ok(());
    }

    replay_to(&mut gs, opts.seat, opts.turn, &mut rng, &brain)?;

    // From here the position is fixed; every line is a clone of it.
    let position = gs.clone();
    let root = game_setup::generate_possible_actions(&position);
    let legal = distinct_plays(&root).len();
    let mut prefixes = Vec::new();
    grow(
        &position,
        opts.seat,
        opts.branch,
        opts.depth,
        0,
        &mut Vec::new(),
        &mut prefixes,
        &brain,
    );
    // A zero-length prefix can only appear when there was nothing to branch on.
    prefixes.retain(|p| !p.is_empty());
    if prefixes.is_empty() {
        return Err(format!(
            "no plays available at turn {} for seat {} (phase {:?})",
            opts.turn, opts.seat, position.current_phase
        ));
    }

    let lines: Vec<Line> = prefixes
        .iter()
        .map(|p| resolve(&position, p, opts.seat, &brain))
        .collect();
    // A single "best" is only meaningful when one line actually wins on the
    // solver's value. Ties are reported as ties: inventing a tie-break here
    // would be inventing the scorer the user wants trained, and the whole point
    // of this table is to show the numbers before anything ranks them.
    let best = {
        let scored: Vec<(usize, f32)> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.check.as_ref().map(|c| (i, c.value)))
            .collect();
        let max = scored.iter().map(|&(_, v)| v).fold(f32::NEG_INFINITY, f32::max);
        // Compare at the precision the table prints. Two values that differ in
        // the fourth decimal are the same row to the reader, and calling one of
        // them "best" would be an artefact of the format.
        let key = |v: f32| (v * 1000.0).round() as i64;
        let winners: Vec<usize> = scored
            .iter()
            .filter(|&&(_, v)| key(v) == key(max))
            .map(|&(i, _)| i)
            .collect();
        if winners.len() == 1 {
            Some(winners[0])
        } else {
            None
        }
    };

    let text = text_report(&opts, &position, legal, &lines, best);
    print!("{text}");
    if let Some(path) = &opts.text {
        std::fs::write(path, &text).map_err(|e| format!("write {path}: {e}"))?;
    }
    if let Some(path) = &opts.html {
        let html = html_report(&opts, &position, legal, &lines, best);
        std::fs::write(path, html).map_err(|e| format!("write {path}: {e}"))?;
        eprintln!("wrote {path}");
    }
    Ok(())
}

/// SplitMix64 finalizer, matching `bot_arena::splitmix64` so the deal for
/// `(seed, game)` is the same one the arena plays.
fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = z;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("turn_tree: {error}");
        std::process::exit(1);
    }
}
