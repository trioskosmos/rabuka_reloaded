use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use rabuka_engine::bot::encoding::{
    action_type_index, ActionEncoding, EncodedState, ACTION_ENC_DIM, ORACLE_DIM,
};
use rabuka_engine::bot::neural::PolicyNet;
use rabuka_engine::bot::{registry::BotKind, strategy_v2, strategy_v3, PublicObservation};
use rabuka_engine::card::CardDatabase;
use rabuka_engine::card_loader;
use rabuka_engine::deck_builder::Deck;
use rabuka_engine::deck_parser::DeckParser;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::{GameResult, GameState};
use rabuka_engine::turn::TurnEngine;
use rand::{Rng, SeedableRng};

// ── Coarse per-step profiling (PPO_PROFILE=1) ──────────────────────────────
// Where does the ~8ms/game-step go? Drop-guard timers accumulate microseconds
// per segment; the Done line dumps the split. OFF by default: when the flag
// is clear each timer is one relaxed atomic load, and the mutex below is only
// ever touched in diagnostic runs. The single mutex is fine even when on -
// diagnostic mode is single-purpose and the numbers only need to be honest,
// not perfectly precise.
#[derive(Clone, Copy, PartialEq)]
enum Seg {
    Env,     // per-step std::env::var reads in the hot loop
    Auto,    // auto_advance_one / advance_phase
    Gen,     // generate_possible_actions
    Obs,     // PublicObservation + state encode + action encodes
    Net,     // PolicyNet::evaluate_actions
    Opp,     // opponent bot decisions (v7 strategy / league nets)
    Exec,    // execute_action
    Setup,   // setup_game + V3Plan::detect per game
    Victory, // check_victory_condition per iteration
    Game,    // whole play_one_game (brackets everything else)
}

#[derive(Default)]
struct Prof {
    seg_us: [u64; 10],
    iters: u64,
}

static PROF_ON: AtomicBool = AtomicBool::new(false);
static PROF: Mutex<Option<Prof>> = Mutex::new(None);

fn prof_add(seg: Seg, us: u64) {
    if !PROF_ON.load(Ordering::Relaxed) {
        return;
    }
    let mut g = PROF.lock().unwrap();
    let p = g.get_or_insert_with(Prof::default);
    p.seg_us[seg as usize] += us;
    if seg == Seg::Gen {
        p.iters += 1;
    }
}

struct SegTimer(Seg, Instant);

impl SegTimer {
    fn start(seg: Seg) -> Self {
        Self(seg, Instant::now())
    }
}

impl Drop for SegTimer {
    fn drop(&mut self) {
        prof_add(self.0, self.1.elapsed().as_micros() as u64);
    }
}

// Hoisted OUT of the hot loop: these were read with std::env::var on EVERY
// engine iteration. On Windows env access takes the process-wide environment
// lock, so with N lanes in one process the loop serialised on that lock -
// the measured `Wait:EventPairLow` lane-scaling cap. Env vars are constant
// for the life of the process; read them exactly once.
static PPO_SEATS: LazyLock<u8> = LazyLock::new(|| {
    std::env::var("PPO_SEATS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2) // 1 = P1 only, 2 = both
});
static PPO_EPS: LazyLock<f32> = LazyLock::new(|| {
    std::env::var("PPO_EPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|e: &f32| e.is_finite() && *e >= 0.0 && *e <= 1.0)
        .unwrap_or(0.0)
});

const TRAJECTORY_MAGIC: u32 = 0x5242504B;
// 6 = v5 + per-step oracle block (ORACLE_DIM f32s, header field 4) + the net
// OWNING mulligan/live-set decisions (they are now recorded steps; see the
// action loop). 5 = raw rewards + per-step opponent-next-action type (see
// Step below). 4 = raw rewards. Every step stores reward 0 except each seat's
// LAST recorded step, which carries the game outcome signed by that seat
// (`done` set too).
// v3 pre-discounted the terminal reward at collection time (PPO_DISCOUNT
// backwards from the terminal step), which forced a trainer into an impossible
// choice: skip GAE entirely, or apply its own gamma on top and double-discount.
// Credit assignment now belongs entirely to the trainer's GAE-lambda.
// Bumped from 3 when raw-reward collection started; readers must dispatch on
// the version, because a v3 reader fed a v4 file would treat the raw rewards
// as pre-discounted and silently mis-train. v5 appends one u8 per step AFTER
// the v4 fields. v6 appends ORACLE_DIM f32s per step after the v5 byte and
// widens the header to 20 bytes; the trainer dispatches on the version.
const TRAJECTORY_VERSION: u32 = 6;

/// A single step in a trajectory, with ALL legal actions recorded.
struct Step {
    state_flat: Vec<f32>,
    // All legal actions
    actions: Vec<ActionEncoding>,
    // Index of chosen action
    chosen_idx: u16,
    old_log_prob: f32,
    old_value: f32,
    reward: f32,
    done: bool,
    // Which seat made this decision. RL trains on BOTH seats' self-play steps
    // from one trajectory, so the terminal reward must be sign-flipped for P2's
    // steps - otherwise every P2 decision would be optimised toward P1 winning.
    seat: u8,
    // v5: the action TYPE (0..25, encoding.rs `action_type_index`) of the next
    // real (non-RPS/order) decision by the OTHER seat after this one; 255 =
    // none happened (game ended, or the corpus predates v5). Training-only
    // auxiliary target - the Jaxcalibur opponent-model loss - it plays no role
    // in the importance ratio or the export.
    opp_next_type: u8,
    // v6: train-time-only oracle block (Suphx guiding) - the net's embedding
    // summary of the opponent's ACTUAL hand at this step. Written into the
    // trajectory, consumed by the trainer behind an annealed dropout mask,
    // never exported.
    oracle: Vec<f32>,
}

// ── Opponent league ────────────────────────────────────────────────────────
//
// `PPO_OPP_BOT` trains against ONE fixed opponent, and that is the documented
// cause of this project's 47.3% -> 37.5% PPO regression: a policy trained only
// against the latest self learns to beat itself and forgets how to beat
// anything else. The league replaces the fixed rung with a mixture drawn per
// game.
//
// What this can actually do is narrower than the article's league, and the
// difference is worth stating: the archive is a directory of `save_weights`
// files, so a "past checkpoint" is a frozen policy this project once had, not
// a snapshot taken during the current run. That is enough to break the
// single-opponent loop - the failure mode being fixed - without pretending to
// be an asynchronous population.

/// Where the opponent seat's policy comes from, one draw per game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeagueSlot {
    /// The learner's own current weights: a mirror.
    SelfPlay,
    /// A frozen checkpoint from `PPO_LEAGUE`.
    Checkpoint,
    /// The rule-based ladder bot (`PPO_OPP_BOT`, default v7).
    Heuristic,
    /// Uniform random, the explorer that keeps a degenerate policy from being
    /// the only thing the learner ever sees.
    Random,
}

impl LeagueSlot {
    fn idx(self) -> usize {
        match self {
            LeagueSlot::SelfPlay => 0,
            LeagueSlot::Checkpoint => 1,
            LeagueSlot::Heuristic => 2,
            LeagueSlot::Random => 3,
        }
    }

    fn label(self) -> &'static str {
        match self {
            LeagueSlot::SelfPlay => "self",
            LeagueSlot::Checkpoint => "checkpoint",
            LeagueSlot::Heuristic => "heuristic",
            LeagueSlot::Random => "random",
        }
    }
}

/// 60/25/10/5, the article's mixture. The weights are the whole point: the
/// majority of games must be against the current policy (or the learner
/// optimises for opponents it will never face) and a substantial minority must
/// not be, or the loop closes again.
///
/// `PPO_LEAGUE_MIX="0.55,0.15,0.25,0.05"` overrides (self, checkpoint,
/// heuristic, random; must sum to ~1). Why overridable: the gate metric is
/// specifically "beat v7", but the default mix gives v7 only 10% of training
/// games - both 100-cycle arms plateaued at ~20-24% with that share. The
/// article's mix serves a generalisation goal; a run whose success metric is
/// one fixed opponent can justify weighting that opponent heavier.
const LEAGUE_MIX: [(LeagueSlot, f64); 4] = [
    (LeagueSlot::SelfPlay, 0.60),
    (LeagueSlot::Checkpoint, 0.25),
    (LeagueSlot::Heuristic, 0.10),
    (LeagueSlot::Random, 0.05),
];

/// Parse `PPO_LEAGUE_MIX` (see [LEAGUE_MIX]); falls back to the default on
/// any malformation, because a silently-defaulted mix is recoverable while a
/// panicked collector kills the overnight loop.
fn league_mix() -> [(LeagueSlot, f64); 4] {
    let Some(spec) = std::env::var("PPO_LEAGUE_MIX").ok() else {
        return LEAGUE_MIX;
    };
    let vals: Vec<f64> = spec
        .split(',')
        .map(|s| s.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .unwrap_or_else(|e| {
            eprintln!("PPO_LEAGUE_MIX={spec}: {e}; using default mix");
            return Vec::new();
        });
    if vals.len() != 4 || vals.iter().any(|v| !v.is_finite() || *v < 0.0) {
        eprintln!("PPO_LEAGUE_MIX={spec}: need 4 non-negative numbers; using default mix");
        return LEAGUE_MIX;
    }
    let sum: f64 = vals.iter().sum();
    if (sum - 1.0).abs() > 0.05 {
        eprintln!("PPO_LEAGUE_MIX={spec}: sums to {sum}, not ~1; using default mix");
        return LEAGUE_MIX;
    }
    [
        (LeagueSlot::SelfPlay, vals[0]),
        (LeagueSlot::Checkpoint, vals[1]),
        (LeagueSlot::Heuristic, vals[2]),
        (LeagueSlot::Random, vals[3]),
    ]
}

struct League {
    archive: Vec<(String, PolicyNet)>,
}

impl League {
    fn load(dir: &str) -> Self {
        let mut paths: Vec<std::path::PathBuf> = match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "bin"))
                .collect(),
            Err(e) => {
                // A missing directory is a hard error: a run that silently
                // collects 100% self-play while believing it sampled a league
                // is exactly the kind of quiet failure this project keeps
                // finding in its own tooling.
                panic!("PPO_LEAGUE={dir}: {e}");
            }
        };
        paths.sort();
        let mut archive = Vec::new();
        for p in paths {
            let mut net = PolicyNet::new();
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            match net.load_weights(p.to_str().unwrap_or_default()) {
                Ok(()) => archive.push((name, net)),
                Err(e) => eprintln!("league: skipping {} ({e})", p.display()),
            }
        }
        // An EMPTY archive is legal and must not panic: a fresh training run
        // starts with one, and checkpoints only exist after a first successful
        // collect — making it an error deadlocks the cold start. (Measured the
        // hard way: the first overnight launch burned ~50 cycles in ~90 seconds
        // failing exactly here.) The mix degrades to self/heuristic/random, and
        // the checkpoint slot fills as cycles promote. A MISSING directory
        // stays a hard error: a typo'd path silently collecting 100% self-play
        // while believing it sampled a league is the kind of quiet failure this
        // project keeps finding in its own tooling.
        if archive.is_empty() {
            eprintln!(
                "PPO_LEAGUE={dir}: no checkpoints yet; the checkpoint slot \
                 degrades to self-play until the first promotion"
            );
        }
        Self { archive }
    }

    fn draw(&self, rng: &mut impl Rng, mix: &[(LeagueSlot, f64); 4]) -> (LeagueSlot, Option<usize>) {
        let u: f64 = rng.gen();
        let mut acc = 0.0;
        for &(slot, weight) in mix {
            acc += weight;
            if u < acc {
                return match slot {
                    // An empty archive degrades to self-play: `gen_range(0..0)`
                    // panics, and the cold start has an empty archive by
                    // definition. See `League::load`.
                    LeagueSlot::Checkpoint if !self.archive.is_empty() => (
                        slot,
                        Some(rng.gen_range(0..self.archive.len())),
                    ),
                    LeagueSlot::Checkpoint => (LeagueSlot::SelfPlay, None),
                    _ => (slot, None),
                };
            }
        }
        (LeagueSlot::SelfPlay, None)
    }
}

/// The opponent seat's action when the league draws a network.
///
/// SAMPLE, not argmax. The original design argued a league member is a FIXED
/// policy, so argmax removes noise "for no gain" - and produced the measured
/// death of the corpus: two deterministic policies in a symmetric game draw
/// every time (collect_18: 0 wins / 254 games vs self, 0 / 94 vs checkpoint,
/// 358 draws out of 400 games overall). ~85% of the corpus then carries zero
/// reward and zero gradient; only the 10% v7 and 5% random slots taught
/// anything. AlphaStar's league opponents play their stochastic policies for
/// exactly this reason: sampling breaks the mirror symmetry, decisive games
/// reappear, and every slot contributes signal.
fn net_sample_action(
    net: &PolicyNet,
    gs: &GameState,
    actions: &[game_setup::Action],
    me: u8,
    rng: &mut impl Rng,
) -> game_setup::Action {
    let (enc_state, action_encs) = {
        let _t = SegTimer::start(Seg::Obs);
        let obs = PublicObservation::from_state(gs, me);
        let enc_state = net.encode_state(&obs);
        let action_encs: Vec<ActionEncoding> = actions
            .iter()
            .map(|a| ActionEncoding::from_action(a, &obs))
            .collect();
        (enc_state, action_encs)
    };
    let logits = {
        let _t2 = SegTimer::start(Seg::Net);
        net.evaluate_actions(&enc_state, &action_encs).0
    };
    let probs = softmax(&logits);
    let idx = sample_from_probs(&probs, rng);
    actions[idx.min(actions.len() - 1)].clone()
}

/// Pure per-game seeds: the deal for game `N` is a function of
/// `(PPO_SEED, N)` and nothing else. That is what makes a lane's game
/// identical no matter which lane ran it or when - the property the arena's
/// `game_seeds` documents - and it replaces the old advancing-global-LCG
/// deals, which were sequential-only by construction.
fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = z;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn collect_game_seeds(base: u64, game: u32) -> (u32, u64) {
    let mixed = splitmix64(base ^ u64::from(game).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let engine = (mixed % u64::from(u32::MAX)) as u32 + 1;
    (engine, mixed ^ 0x5EED_1234_ABCD_0001)
}

/// Everything one game needs that is READ-ONLY across lanes. The network and
/// league archive are immutable for the whole collection run, so sharing
/// references is enough; every mutable thing (GameState, plans, bot rng,
/// trajectory) is per-game local.
struct CollectCtx<'a> {
    db: &'a Arc<CardDatabase>,
    t1: &'a Deck,
    t2: &'a Deck,
    league: Option<&'a League>,
    network: &'a PolicyNet,
    mix: &'a [(LeagueSlot, f64); 4],
    imitation: bool,
    mirror: bool,
    opp_kind: BotKind,
    opponent_present: bool,
    ppo_seed: u64,
}

/// One finished game as pure data: the unit a lane hands back and the merge
/// folds in game order.
struct GameOutput {
    trajectory: Vec<Step>,
    slot: LeagueSlot,
    net_wins: bool,
    net_p2: bool,
    net_loss: bool,
    p1_win: bool,
    stalled: bool,
}

fn play_one_game(game_idx: u32, ctx: &CollectCtx) -> GameOutput {
    let _t = SegTimer::start(Seg::Game);
    play_one_game_inner(game_idx, ctx)
}

fn play_one_game_inner(game_idx: u32, ctx: &CollectCtx) -> GameOutput {
    let (engine_seed, bot_seed) = collect_game_seeds(ctx.ppo_seed, game_idx);
    // Thread-local engine RNG: per-game deal, lanes-safe by construction.
    rabuka_engine::rng::seed(engine_seed);
    let mut rng = rand::rngs::StdRng::seed_from_u64(bot_seed);

    let (mut gs, plan_p1, plan_p2) = {
        let _t = SegTimer::start(Seg::Setup);
        let mut gs = setup_game(ctx.db, ctx.t1, ctx.t2);
        let plan_p1 = strategy_v3::V3Plan::detect(&gs, 0, ctx.db);
        let plan_p2 = strategy_v3::V3Plan::detect(&gs, 1, ctx.db);
        (gs, plan_p1, plan_p2)
    };
    let mut trajectory: Vec<Step> = Vec::with_capacity(200);
    // v5 opponent-next-action backfill: indices of recorded steps whose
    // "next real action by the OTHER seat" has not been observed yet. Any
    // non-RPS/order decision by the other seat resolves them (v6: mulligan
    // and live-set now count - the net owns and records them).
    let mut pending_opp: Vec<usize> = Vec::new();
    // One draw per game, fixed for the whole game: an opponent that changed
    // mid-game would be a single policy that exists nowhere, and the
    // trajectory would describe a match against it. Drawn from THIS game's
    // own rng, so the draw is part of the game's determinism.
    let (slot, member) = match ctx.league {
        Some(l) => l.draw(&mut rng, ctx.mix),
        None => (LeagueSlot::Heuristic, None),
    };
    let mut last_turn = 0u8;
    let mut stuck = 0u32;
    let mut stalled = false;

    if game_idx == 0 {
        eprintln!(
            "  Game 0 after setup: turn={} phase={:?} result={:?}",
            gs.turn_number, gs.current_phase, gs.game_result
        );
    }

    for step_i in 0..500 {
        {
            let _t = SegTimer::start(Seg::Victory);
            TurnEngine::check_victory_condition(&mut gs);
        }
        if gs.game_result != GameResult::Ongoing {
            break;
        }

        if gs.turn_number == last_turn {
            stuck += 1;
            if stuck > 200 {
                stalled = true;
                break;
            }
        } else {
            stuck = 0;
            last_turn = gs.turn_number;
        }
        if step_i == 499 {
            // Step cap reached with the game still ongoing: same failure
            // class as the stuck counter, different trigger.
            stalled = true;
        }

        // Debug: log phase transitions for game 0
        if game_idx == 0
            && (step_i % 50 == 0 || std::env::var_os("PPO_TRACE_PHASE").is_some())
        {
            eprintln!(
                "  [{:3}] turn={} phase={:?} pending={} ap={}",
                step_i,
                gs.turn_number,
                gs.current_phase,
                gs.has_pending_choice(),
                gs.active_player().id
            );
        }

        // Auto-advance phases that need no player choice
        let advanced = {
            let _t = SegTimer::start(Seg::Auto);
            game_setup::auto_advance_one(&mut gs)
        };
        if advanced {
            continue;
        }

        let actions = {
            let _t = SegTimer::start(Seg::Gen);
            game_setup::generate_possible_actions(&gs)
        };
        if actions.is_empty() {
            let _t = SegTimer::start(Seg::Auto);
            TurnEngine::advance_phase(&mut gs);
            continue;
        }

        // Which seat is acting. A pending CHOICE can belong to the player who is not
        // the active player, so `active_player()` alone would mis-attribute
        // steps - the same trap `bot_arena::decision_player` exists to avoid.
        let acting_p1 = if gs.can_player_act(0) {
            true
        } else if gs.can_player_act(1) {
            false
        } else {
            gs.active_player().id == gs.player1.id
        };
        let me = u8::from(!acting_p1);
        let plan = if acting_p1 { &plan_p1 } else { &plan_p2 };

        // Was std::env::var("PPO_SEATS") read on EVERY loop iteration - the
        // Windows env lock serialised lanes; see PPO_SEATS above for detail.
        let record_seat: u8 = *PPO_SEATS;
        let net_seat: Option<u8> = if ctx.imitation {
            Some(0)
        } else if ctx.league.is_some() {
            // The opponent seat belongs to the league, so recording it would
            // train the learner to imitate a DIFFERENT policy - the exact
            // thing a league exists to avoid. Force the learner's own seat.
            Some(1)
        } else if ctx.mirror {
            // Pure self-play: both seats are the network.
            None
        } else if record_seat == 2 {
            None
        } else {
            Some(1)
        };
        let should_record = !ctx.imitation
            && match net_seat {
                None => true,
                Some(s) => me == s,
            };

        let me_is_net = match net_seat {
            None => true,
            Some(s) => me == s,
        };
        let mulligan = matches!(
            gs.current_phase,
            rabuka_engine::game_state::Phase::MulliganFirstAttacker
                | rabuka_engine::game_state::Phase::MulliganSecondAttacker
        );
        let structural = mulligan
            || matches!(
                gs.current_phase,
                rabuka_engine::game_state::Phase::RockPaperScissors
                    | rabuka_engine::game_state::Phase::ChooseFirstAttacker
            );
        let live_set = matches!(
            gs.current_phase,
            rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker
                | rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker
        );

        let mut recorded = false;
        // v6 STRUCTURAL OWNERSHIP: the net seat now plays mulligan and live
        // set itself (recorded, like Main). Only RPS gestures and the
        // attacker-order pick stay deterministic: RPS carries no information
        // (blind simultaneous pick - any policy is an equilibrium), and the
        // arena's attacker-order rule is the measurement baseline this
        // project's ladder numbers are defined against.
        let action = if structural {
            let _t = SegTimer::start(Seg::Opp);
            choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
        } else if should_record && !ctx.imitation && actions.len() > 1 {
            let (enc_state, action_encs) = {
                let _t = SegTimer::start(Seg::Obs);
                let obs = PublicObservation::from_state(&gs, me);
                let enc_state = ctx.network.encode_state(&obs);
                let action_encs: Vec<ActionEncoding> = actions
                    .iter()
                    .map(|a| ActionEncoding::from_action(a, &obs))
                    .collect();
                (enc_state, action_encs)
            };
            let (logits, value) = {
                let _t = SegTimer::start(Seg::Net);
                ctx.network.evaluate_actions(&enc_state, &action_encs)
            };
            let probs = softmax(&logits);
            // Was std::env::var("PPO_EPS") per decision - see PPO_EPS above.
            let eps: f32 = *PPO_EPS;
            let (chosen_idx, log_prob) = if eps > 0.0 && rng.gen::<f32>() < eps {
                let idx = rng.gen_range(0..actions.len());
                let behavior_prob = (1.0 - eps) * probs[idx] + eps / actions.len() as f32;
                (idx, behavior_prob.max(1e-10).ln())
            } else {
                let idx = sample_from_probs(&probs, &mut rng);
                (idx, (probs[idx] + 1e-10).ln())
            };
            trajectory.push(Step {
                state_flat: enc_state.flatten(),
                actions: action_encs,
                chosen_idx: chosen_idx as u16,
                old_log_prob: log_prob,
                old_value: value,
                reward: 0.0,
                done: false,
                seat: me,
                opp_next_type: 255,
                oracle: ctx
                    .network
                    .oracle_features(&gs.seat_player(1 - me).hand.cards),
            });
            recorded = true;
            actions[chosen_idx].clone()
        } else if ctx.imitation && acting_p1 && actions.len() > 1 {
            let obs = PublicObservation::from_state(&gs, 0);
            let enc_state = ctx.network.encode_state(&obs);
            let action_encs: Vec<ActionEncoding> = actions
                .iter()
                .map(|a| ActionEncoding::from_action(a, &obs))
                .collect();
            let (_logits, value) = ctx.network.evaluate_actions(&enc_state, &action_encs);
            let target = choose_v7_action(&gs, &actions, 0, &plan_p1);
            let idx = action_index(&actions, &target);
            trajectory.push(Step {
                state_flat: enc_state.flatten(),
                actions: action_encs,
                chosen_idx: idx as u16,
                old_log_prob: 0.0,
                old_value: value,
                reward: 0.0,
                done: false,
                seat: me,
                opp_next_type: 255,
                oracle: ctx.network.oracle_features(&gs.seat_player(1).hand.cards),
            });
            recorded = true;
            actions[idx].clone()
        } else if ctx.opponent_present {
            // Opponent seat: structural phases via the registry (the league
            // members keep their heuristic mulligan/live-set), Main via the
            // league draw. The net seat reaching here means a forced
            // single-action decision (len <= 1) - take it, nothing to learn.
            if ctx.league.is_some() && me_is_net {
                actions[0].clone()
            } else if mulligan || live_set {
                let _t = SegTimer::start(Seg::Opp);
                choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
            } else {
                match (slot, member) {
                    (LeagueSlot::SelfPlay, _) => {
                        net_sample_action(ctx.network, &gs, &actions, me, &mut rng)
                    }
                    (LeagueSlot::Checkpoint, Some(i)) => {
                        match ctx.league.and_then(|l| l.archive.get(i)) {
                            Some((_, net)) => {
                                net_sample_action(net, &gs, &actions, me, &mut rng)
                            }
                            None => {
                                let _t = SegTimer::start(Seg::Opp);
                                choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
                            }
                        }
                    }
                    (LeagueSlot::Random, _) => {
                        let idx = rng.gen_range(0..actions.len());
                        actions[idx].clone()
                    }
                    _ => {
                        let _t = SegTimer::start(Seg::Opp);
                        choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
                    }
                }
            }
        } else {
            let idx = rng.gen_range(0..actions.len());
            actions[idx].clone()
        };

        // v5 aux-target backfill (see pending_opp above): a real decision by
        // seat X resolves every pending step made by the other seat, then a
        // recorded step registers itself. Order matters - the resolution uses
        // THIS decision, the registration waits for the NEXT other-seat one.
        // v6: mulligan/live-set decisions count as real now (the net owns
        // them); only RPS gestures and the attacker-order pick are excluded.
        if !structural {
            let atype = action_type_index(&action.action_type);
            let mut still_pending = Vec::new();
            for idx in pending_opp.drain(..) {
                if trajectory[idx].seat != me {
                    trajectory[idx].opp_next_type = atype;
                } else {
                    still_pending.push(idx);
                }
            }
            pending_opp = still_pending;
            if recorded {
                pending_opp.push(trajectory.len() - 1);
            }
        }

        {
            let _t = SegTimer::start(Seg::Exec);
            execute_action(&mut gs, &action);
        }
    }

    let p1z = gs.player1.success_live_card_zone.cards.len();
    let p2z = gs.player2.success_live_card_zone.cards.len();

    let net_p2 = !ctx.imitation && !ctx.mirror && net_seat_had_opponent();
    if std::env::var_os("PPO_TRACE_END").is_some() {
        eprintln!(
            "  END p1z={} p2z={} steps={} turns={} result={:?}",
            p1z,
            p2z,
            trajectory.len(),
            gs.turn_number,
            gs.game_result
        );
    }
    let net_wins = if net_p2 {
        p2z >= 3 && p1z < 3
    } else {
        p1z >= 3 && p2z < 3
    };

    // v4 rewards are RAW (see TRAJECTORY_VERSION). Each seat's last recorded
    // step carries the game outcome signed by that seat, with `done` set.
    let final_reward = if p1z >= 3 && p2z <= 2 {
        1.0f32
    } else if p2z >= 3 && p1z <= 2 {
        -1.0f32
    } else {
        0.0f32
    };
    let sign_for = |seat: u8| if seat == 0 { 1.0f32 } else { -1.0f32 };
    for step in trajectory.iter_mut() {
        step.reward = 0.0;
        step.done = false;
    }
    for seat in 0..=1u8 {
        if let Some(idx) = trajectory.iter().rposition(|s| s.seat == seat) {
            trajectory[idx].reward = final_reward * sign_for(seat);
            trajectory[idx].done = true;
        }
    }

    GameOutput {
        trajectory,
        slot,
        net_wins,
        net_p2,
        net_loss: net_p2 && p1z >= 3,
        p1_win: p1z >= 3,
        stalled,
    }
}


fn main() {
    rabuka_engine::core::runtime_flags::set_training_mode(true);    let cards_path = std::path::Path::new("../cards/cards.json");
    let cards = card_loader::CardLoader::load_cards_from_file(cards_path).unwrap();
    let mut db = Arc::new(CardDatabase::load_or_create(cards));

    // Deck to imitate on. Defaults to the deck the arena scores against
// (`5CP3Z idou`); the previous hardcoded `fade deck` meant every trajectory
// collected here described a different game from the one the learned policy is
// ever evaluated on, which is the same class of mistake `bin_common::load_deck`
// panics on ("a typo used to measure a different game than the one named").
let deck_name = std::env::var("PPO_DECK").unwrap_or_else(|_| "5CP3Z idou".to_string());
    let deck_path = std::path::Path::new("../web_ui/decks").join(format!("{deck_name}.txt"));
    let deck = DeckParser::parse_deck_file(&deck_path)
        .unwrap_or_else(|e| panic!("parse deck {}: {e}", deck_path.display()));
    let card_numbers = DeckParser::deck_list_to_card_numbers(&deck);

    // `u32`, not `u8`: at u8 a request for 1500 games parsed as 244 and the run
    // stopped at 200 games without any error, so a corpus silently ~7x smaller
    // than asked for looks exactly like a successful run.
let num_games: u32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    // Seeded RNG for every bot-decision draw (action sampling, eps-greedy,
    // league draw, random-slot actions). The deck deal is already
    // deterministic -- the engine's global LCG is constant-seeded on desktop --
    // so `thread_rng()` was the ONE source of non-reproducibility left in
    // collection: the same weights, seeds and flags re-run produced a
    // different corpus, which made trainer-side bugs unfalsifiable.
    // `PPO_SEED` varies it explicitly when a fresh sample is wanted.
    let ppo_seed: u64 = std::env::var("PPO_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x5EED_2026_1031);
    // The main-thread rng seeded here is a relic of the pre-lane design: all
    // decision randomness now lives in each lane's own seeded StdRng, so this
    // one stays only to keep the seeding story in one visible place.
    #[allow(unused_variables)]
    let mut rng = rand::rngs::StdRng::seed_from_u64(ppo_seed);
    let imitation = std::env::var("PPO_BEHAVIOR").is_ok_and(|value| value == "v7");
    let opponent_v7 = std::env::var("PPO_OPPONENT").is_ok_and(|value| value == "v7");
    // The opponent is either the ladder bot, or - when `PPO_OPP_BOT=mirror` /
    // unset and no opponent is requested - nobody (pure self-play).
    let opp_name = std::env::var("PPO_OPP_BOT").unwrap_or_else(|_| "v7".to_string());
    let mirror = opp_name == "mirror" || opp_name == "self";
    let opp_kind = ladder_opponent();
    // `PPO_LEAGUE=<dir>` turns the fixed opponent into a mixture drawn per game
    // (see the league block above). Unset means the old single-opponent path,
    // unchanged.
    let league = std::env::var("PPO_LEAGUE").ok().map(|dir| {
        let loaded = League::load(&dir);
        eprintln!(
            "PPO league: {} checkpoint(s) from {dir}: {}",
            loaded.archive.len(),
            loaded
                .archive
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        loaded
    });
    // A ladder rung must always be present: `PPO_OPP_BOT=v1` means "beat v1",
    // so the opponent seat is filled whether or not `PPO_OPPONENT` was set.
    let opponent_present = league.is_some()
        || (!mirror && (opponent_v7 || std::env::var_os("PPO_OPP_BOT").is_some()));
    eprintln!(
        "PPO opponent: {} (mirror={}, engaged={})",
        opp_name,
        mirror,
        opponent_present
    );
    let out_path = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "../training/ppo_trajectories.bin".into());
    let weights_path = std::env::args().nth(3);

    let mut network = PolicyNet::new();
    if let Some(ref wp) = weights_path {
        network.load_weights(wp).expect("load weights");
        eprintln!("Loaded weights from {}", wp);
    } else {
        // A fresh rollout must use the SAME initialisation the trainer will
        // warm-start from. Leaving this at `PolicyNet::new()` (all zeros, uniform
        // policy) while the trainer starts from Xavier means the importance
        // ratio compares two different policies on iteration 0 - PPO's central
        // assumption broken before the first update, which diverged to
        // |dlog ratio| ~ 1e12 and a NaN value loss.
        network.init_random(0xC0FFEE);
        eprintln!("No weights -- Xavier-initialised policy (seed 0xC0FFEE)");
    }

    let (t1, t2) =
        game_setup::build_two_decks(&mut db, &card_numbers, &card_numbers).unwrap();

    // BufWriter is NOT optional here: the serializer emits state_flat one f32
    // per write_all (2,248 calls per step). Unbuffered, that was ~3.4M
    // syscalls for a 60-game run - 79% of the collector's wall time, more
    // than the engine and the network combined. Measured before/after in the
    // same session: 136 -> ~600+ steps/s single-lane.
    let mut out = std::io::BufWriter::with_capacity(1 << 20, File::create(&out_path).expect("create output"));
    let state_dim = EncodedState::state_dim();
    let state_dim_u32 = state_dim as u32;
    out.write_all(&TRAJECTORY_MAGIC.to_le_bytes()).unwrap();
    out.write_all(&TRAJECTORY_VERSION.to_le_bytes()).unwrap();
    out.write_all(&state_dim_u32.to_le_bytes()).unwrap();
    out.write_all(&(ACTION_ENC_DIM as u32).to_le_bytes()).unwrap();
    // v6 header: the per-step oracle block width (Suphx guiding features).
    out.write_all(&(ORACLE_DIM as u32).to_le_bytes()).unwrap();

    let mut total_steps: u64 = 0;
    let mut p1_wins = 0u32;
    let mut stalled_games = 0u32;
    // Per-slot tally. A league run that reports only an aggregate win rate
    // cannot tell "the learner is improving" from "this iteration drew easy
    // opponents", so the split is reported whether or not a league is active.
    let mut slot_games = [0u32; 4];
    let mut slot_wins = [0u32; 4];
    let mut net_wins_total = 0u32;
    let mut net_losses_total = 0u32;
    let start = std::time::Instant::now();

    let jobs: usize = std::env::var("PPO_JOBS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|j| (1..=64).contains(j))
        .unwrap_or(1);
    if jobs > 1 {
        // Whole-game lanes already fill the machine. The v7 ladder bot's
        // ISMCTS defaults its per-decision pool to available_parallelism-1,
        // so N lanes would spawn N*11 threads per decision - measured as
        // TOTAL serialization (8 lanes = 99% of ONE core, 1.18x instead of
        // ~7x), the exact trap bot_arena documents and pins. `jobs` in the
        // pools only changes speed, so forcing 1 here is safe for results.
        // An explicit value from the caller still wins.
        for key in ["V9_JOBS", "V7_ISMCTS_JOBS"] {
            if std::env::var_os(key).is_none() {
                // SAFETY: single-threaded here; the lanes are spawned later.
                unsafe { std::env::set_var(key, "1") };
            }
        }
        eprintln!("PPO lanes={} (nested search pools pinned to 1 unless already set)", jobs);
    }
    let mix = league_mix();
    let ctx = CollectCtx {
        db: &db,
        t1: &t1,
        t2: &t2,
        league: league.as_ref(),
        network: &network,
        mix: &mix,
        imitation,
        mirror,
        opp_kind,
        opponent_present,
        ppo_seed,
    };

    // Whole-game lanes (the bot_arena pattern): each game is self-contained
    // and deterministic given (PPO_SEED, game_idx), so PPO_JOBS changes only
    // speed, never the corpus. Records fold in game order.
    PROF_ON.store(std::env::var("PPO_PROFILE").as_deref() == Ok("1"), Ordering::Relaxed);
    let mut outputs: Vec<Option<GameOutput>> = (0..num_games).map(|_| None).collect();
    {
        let lanes = jobs.min(num_games as usize).max(1);
        if lanes <= 1 {
            for (slot_out, gi) in outputs.iter_mut().zip(0..num_games) {
                *slot_out = Some(play_one_game(gi, &ctx));
            }
        } else {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let per_lane: Vec<Vec<(usize, GameOutput)>> = std::thread::scope(|scope| {
                let next = &next;
                let ctx = &ctx;
                let mut handles = Vec::new();
                for _ in 0..lanes {
                    handles.push(scope.spawn(move || {
                        let mut done: Vec<(usize, GameOutput)> = Vec::new();
                        loop {
                            let i =
                                next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= num_games as usize {
                                break;
                            }
                            done.push((i, play_one_game(i as u32, ctx)));
                        }
                        done
                    }));
                }
                handles
                    .into_iter()
                    .map(|h| h.join().expect("collector lane panicked"))
                    .collect()
            });
            for chunk in per_lane {
                for (i, o) in chunk {
                    outputs[i] = Some(o);
                }
            }
        }
    }

    for (game_idx, slot_out) in outputs.iter_mut().enumerate() {
        let o = slot_out.take().expect("missing game output");
        let stalled = o.stalled;

        let si = o.slot.idx();
        slot_games[si] += 1;
        if o.net_wins {
            slot_wins[si] += 1;
            net_wins_total += 1;
        } else if o.net_p2 && o.net_loss {
            net_losses_total += 1;
        }
        if o.p1_win {
            p1_wins += 1;
        }

        // Write trajectory: [n_steps:u32] [step_1] [step_2] ...
        let n_steps = o.trajectory.len() as u32;
        let _ = out.write_all(&n_steps.to_le_bytes());
        for step in &o.trajectory {
            let n_actions = step.actions.len() as u32;
            // state
            let _ = out.write_all(&state_dim_u32.to_le_bytes());
            for &v in &step.state_flat {
                let _ = out.write_all(&v.to_le_bytes());
            }
            // number of actions
            let _ = out.write_all(&n_actions.to_le_bytes());
            // each action: 15 bytes, see ActionEncoding
            for act in &step.actions {
                let _ = out.write_all(&[act.action_type]);
                let _ = out.write_all(&act.target_card_id.to_le_bytes());
                let _ = out.write_all(&[act.target_zone, act.position, act.ability_index]);
                let _ = out.write_all(&act.choice_option.to_le_bytes());
                let _ = out.write_all(&[act.flags, act.final_cost]);
                let _ = out.write_all(&act.card_index.to_le_bytes());
                let _ = out.write_all(&[act.card_indices_count, 0, 0, 0]);
            }
            // chosen_idx, old_log_prob, old_value, reward, done
            let _ = out.write_all(&step.chosen_idx.to_le_bytes());
            let _ = out.write_all(&step.old_log_prob.to_le_bytes());
            let _ = out.write_all(&step.old_value.to_le_bytes());
            let _ = out.write_all(&step.reward.to_le_bytes());
            let _ = out.write_all(&[step.done as u8]);
            // Trajectory version 3 appends the seat. Version 2 files end here,
            // so a v3 reader must tolerate both or every previously collected
            // corpus becomes unreadable.
            if TRAJECTORY_VERSION >= 3 {
                let _ = out.write_all(&[step.seat]);
            }
            // v5: opponent-next-action type for the aux head (255 = none).
            if TRAJECTORY_VERSION >= 5 {
                let _ = out.write_all(&[step.opp_next_type]);
            }
            // v6: the oracle block (train-time-only Suphx guiding features).
            if TRAJECTORY_VERSION >= 6 {
                debug_assert_eq!(step.oracle.len(), ORACLE_DIM);
                for &v in &step.oracle {
                    let _ = out.write_all(&v.to_le_bytes());
                }
            }
        }
        total_steps += o.trajectory.len() as u64;
        if stalled {
            stalled_games += 1;
        }

        if game_idx % 25 == 0 || game_idx == num_games as usize - 1 {
            eprintln!(
                "Game {}: {} steps (total={}, net_wins={})",
                game_idx + 1,
                o.trajectory.len(),
                total_steps,
                net_wins_total
            );
        }
    }

    let elapsed = start.elapsed().as_secs_f64();
    eprintln!(
        "\nDone: {} games, {} steps, {:.0} steps/s, net_win_rate={:.3} ({}W/{}L), p1_wins={}, stalled_games={}",
        num_games,
        total_steps,
        total_steps as f64 / elapsed.max(0.001),
        (net_wins_total as f64 / (net_wins_total + net_losses_total).max(1) as f64),
        net_wins_total, net_losses_total,
        p1_wins,
        stalled_games
    );
    if stalled_games > 0 {
        // A stalled game is a "draw" that carries no real outcome: it is a
        // phase the collection loop cannot complete, not a 3-3 result. The
        // live-set stall once masked itself as 88 draws per 100 games (see
        // bot_v9_rebuild.md 12.1), so this must be visible in every report.
        eprintln!(
            "WARNING: {} of {} games ended at the step cap or stuck counter - \
             those are stalls, not draws; investigate the phase that hangs",
            stalled_games, num_games
        );
    }
    if PROF_ON.load(Ordering::Relaxed) {
        let prof = PROF.lock().unwrap().take();
        if let Some(p) = prof {
            let total: u64 = p.seg_us.iter().sum();
            let names = [
                "env", "auto", "gen_actions", "obs_encode", "net", "opp_bot", "execute",
                "setup", "victory", "game_total",
            ];
            eprintln!("\nprofile ({} engine iterations, {:.1} ms/iter total accounted):",
                p.iters, total as f64 / p.iters.max(1) as f64 / 1000.0);
            for (i, name) in names.iter().enumerate() {
                eprintln!(
                    "  {:<12} {:>9.1} ms  {:>5.1}%  ({:.3} ms/iter)",
                    name,
                    p.seg_us[i] as f64 / 1000.0,
                    100.0 * p.seg_us[i] as f64 / total.max(1) as f64,
                    p.seg_us[i] as f64 / p.iters.max(1) as f64 / 1000.0,
                );
            }
        }
    }
    eprintln!("Trajectories written to {}", out_path);
    // The split matters more than the aggregate: an aggregate win rate cannot
    // distinguish "the learner improved" from "this batch drew easy opponents".
    if league.is_none() {
        // No league: one fixed opponent, so the mixture labels would lie about a
        // weight nothing sampled.
        eprintln!(
            "  vs {:<10} (fixed, no league)  {:>5} games  net win rate {:.3}",
            opp_kind.name(),
            slot_games[LeagueSlot::Heuristic.idx()],
            slot_wins[LeagueSlot::Heuristic.idx()] as f64
                / slot_games[LeagueSlot::Heuristic.idx()].max(1) as f64
        );
    } else {
        let mix = league_mix();
        for (slot, weight) in mix {
            let i = slot.idx();
            if slot_games[i] > 0 {
                eprintln!(
                    "  vs {:<10} (target {:.0}%)  {:>5} games  net win rate {:.3}",
                    slot.label(),
                    weight * 100.0,
                    slot_games[i],
                    slot_wins[i] as f64 / slot_games[i] as f64
                );
            }
        }
    }
    // Save the policy that generated the data. PPO is only correct if the
    // trainer warm-starts from exactly this network; without it the ratio on
    // iteration 0 is between two different policies and the update diverges.
    let policy_out = std::env::var("PPO_SAVE_POLICY")
        .unwrap_or_else(|_| out_path.replace(".bin", "_policy.bin"));
    network.save_weights(&policy_out).expect("save policy");
    eprintln!("Policy that generated this data saved to {}", policy_out);
}

fn setup_game(db: &Arc<CardDatabase>, t1: &Deck, t2: &Deck) -> GameState {
    rabuka_engine::bin_common::deal_game(db, t1, t2, "p1", "P1", "p2", "P2")
}

fn choose_v7_fallback(actions: &[rabuka_engine::game_setup::Action]) -> rabuka_engine::game_setup::Action {
    actions.first().cloned().unwrap_or(rabuka_engine::game_setup::Action {
        description: "pass".into(),
        description_ja: None,
        action_type: rabuka_engine::game_setup::ActionType::Pass,
        parameters: None,
        selected: None,
    })
}

/// Resolve the ladder opponent from `PPO_OPP_BOT`.
///
/// The ladder exists because mirror self-play is degenerate on this game: two
/// near-uniform policies draw EVERY game (measured 0 wins in 500), so reward is
/// 0 everywhere and PPO has no gradient. A weak opponent that *loses* supplies
/// the signal a mirror cannot. Climb v1 -> v2 -> ... by holding each rung near
/// 50% and only advancing when beaten.
///
/// Defaults to `v7` so existing runs keep their opponent.
/// True when the network plays a single seat against an engaged ladder bot.
/// Centralised so the seat decision in the action loop and the win/loss
/// accounting cannot disagree - they did once, and it reported 0 wins for 120
/// games of a network that was winning as P2.
fn net_seat_had_opponent() -> bool {
    if std::env::var("PPO_BEHAVIOR").is_ok_and(|v| v == "v7") {
        return false;
    }
    // A league run forces the learner onto seat 1 (the opponent seat belongs to
    // the league), so the learner is P2 whatever `PPO_SEATS` says. Without this
    // the win counter reads P1 - the LEAGUE's seat - and reports the learner's
    // win rate as the opponent's.
    if std::env::var_os("PPO_LEAGUE").is_some() {
        return true;
    }
    let opp = std::env::var("PPO_OPP_BOT").unwrap_or_else(|_| "v7".to_string());
    if opp == "mirror" || opp == "self" {
        return false;
    }
    std::env::var("PPO_SEATS")
        .ok()
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(2)
        == 1
}

fn ladder_opponent() -> BotKind {    let name = std::env::var("PPO_OPP_BOT").unwrap_or_else(|_| "v7".to_string());
    match name.as_str() {
        "v1" => BotKind::V1,
        "v2" => BotKind::V2,
        "v3" => BotKind::V3,
        "v4" => BotKind::V4,
        "v5" => BotKind::V5,
        "v6" => BotKind::V6,
        "v7plain" => BotKind::V7Plain,
        "v7" | "v7rollout" => BotKind::V7,
        "v8" => BotKind::V8,
        // v9 is the bot the learned value function is actually being trained FOR.
        // Generating from v8 or a random mirror produces states v9 never visits,
        // which is the wrong distribution for a leaf that will only ever be
        // consulted while v9 searches.
        "v9" => BotKind::V9,
        other => {
            eprintln!("PPO_OPP_BOT={other} is not a known bot; falling back to v7");
            BotKind::V7
        }
    }
}

fn choose_opponent_action(
    gs: &GameState,
    actions: &[rabuka_engine::game_setup::Action],
    me: u8,
    plan: &strategy_v3::V3Plan,
    kind: BotKind,
) -> rabuka_engine::game_setup::Action {
    let policy = strategy_v2::V2Policy::default();
    // RPS and attacker order are structural phases the arena also intercepts
    // before dispatch; here they are decided deterministically per seat so the
    // two sides do not both reach for the same gesture (a tie re-picks forever).
    match gs.current_phase {
        rabuka_engine::game_state::Phase::RockPaperScissors => {
            let wanted = if me == 0 {
                rabuka_engine::game_setup::ActionType::RockChoice
            } else {
                rabuka_engine::game_setup::ActionType::PaperChoice
            };
            actions
                .iter()
                .find(|action| action.action_type == wanted)
                .cloned()
                .unwrap_or_else(|| choose_v7_fallback(actions))
        }
        rabuka_engine::game_state::Phase::ChooseFirstAttacker => {
            // The RPS winner takes second, matching the arena's default so a
            // ladder measurement is comparable with arena numbers.
            let won = gs.rps_winner == Some(if me == 0 { 1 } else { 2 });
            let target = if won {
                rabuka_engine::game_setup::ActionType::ChooseSecondAttacker
            } else {
                rabuka_engine::game_setup::ActionType::ChooseFirstAttacker
            };
            actions
                .iter()
                .find(|a| a.action_type == target)
                .cloned()
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| {
                            a.action_type
                                == rabuka_engine::game_setup::ActionType::ChooseSecondAttacker
                        })
                        .cloned()
                })
                .unwrap_or_else(|| choose_v7_fallback(actions))
        }
        rabuka_engine::game_state::Phase::MulliganFirstAttacker
        | rabuka_engine::game_state::Phase::MulliganSecondAttacker => {
            kind.choose_mulligan(gs, actions, &gs.card_database)
        }
        rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker
        | rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker => {
            kind.choose_live_set(gs, actions, &gs.card_database, &policy, plan)
        }
        _ => kind.choose_action(gs, actions, me, &policy, plan),
    }
}

fn choose_v7_action(
    gs: &GameState,
    actions: &[rabuka_engine::game_setup::Action],
    me: u8,
    plan: &strategy_v3::V3Plan,
) -> rabuka_engine::game_setup::Action {
    choose_opponent_action(gs, actions, me, plan, BotKind::V7)
}

fn action_index(actions: &[rabuka_engine::game_setup::Action], target: &rabuka_engine::game_setup::Action) -> usize {
    let target = serde_json::to_string(target).ok();
    actions
        .iter()
        .position(|action| serde_json::to_string(action).ok() == target)
        .unwrap_or(0)
}

fn execute_action(gs: &mut GameState, action: &rabuka_engine::game_setup::Action) {
    let _ = rabuka_engine::bin_common::execute_and_settle(gs, action);
}

fn softmax(logits: &[f32]) -> Vec<f32> {
    let max_val = logits.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = logits.iter().map(|&l| (l - max_val).exp()).collect();
    let sum: f32 = exps.iter().sum();
    exps.iter().map(|&e| e / sum).collect()
}

fn sample_from_probs(probs: &[f32], rng: &mut impl Rng) -> usize {
    let r: f32 = rng.gen_range(0.0..1.0);
    let mut cum = 0.0f32;
    for (i, &p) in probs.iter().enumerate() {
        cum += p;
        if r < cum {
            return i;
        }
    }
    probs.len() - 1
}