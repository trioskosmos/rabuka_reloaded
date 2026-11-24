use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use rabuka_engine::bot::encoding::{
    action_type_index, ActionEncoding, EncodedState, ACTION_ENC_DIM, ORACLE_DIM,
};
use rabuka_engine::bot::neural::PolicyNet;
use rabuka_engine::bot::neural_search::{search_decision, NeuralSearchConfig};
use rabuka_engine::bot::{
    registry::BotKind, strategy_v2, strategy_v3, strategy_v7, PublicObservation,
};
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
//
// `PPO_SEATS` is deliberately GONE. It chose which seat the learner recorded,
// and its default (2 = "both") silently turned `PPO_OPP_BOT=v7` into a mirror:
// both seats were the net, so the "fixed opponent" never acted. The seat is
// now derived per game (see `learner_seat` in `play_one_game_inner`) and
// alternates when a fixed opponent is engaged. Setting the old variable is
// harmless and has no effect.
static PPO_EPS: LazyLock<f32> = LazyLock::new(|| {
    std::env::var("PPO_EPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|e: &f32| e.is_finite() && *e >= 0.0 && *e <= 1.0)
        .unwrap_or(0.0)
});

/// Reward both seats receive when the game does not produce a winner.
///
/// WHY THIS EXISTS AT ALL: with terminal-only reward and `0.0` for a draw, this
/// game's self-play is reward-degenerate. Measured on a Xavier-initialised
/// policy, mirror self-play produced **10/10 draws at turn 1** — the policy
/// repeats one action, the Rule 12-1 protocol fires, the policy answers
/// "Stop", and the game ends 0-0. Every step in every trajectory then carries
/// reward 0, so PPO's advantage is identically 0 and the update is a no-op.
/// That is the mechanical explanation of "it doesn't seem to improve or do
/// anything": it is not a hyperparameter problem, the gradient is zero.
///
/// A negative draw reward makes "end the game now" strictly worse than "keep
/// playing", which is the only way the degenerate attractor has any pressure
/// against it. It is also aligned with the metric: the arena counts wins, so
/// a draw is worth no more than a loss minus the information it wastes.
///
/// `PPO_DRAW_REWARD` overrides it; `PPO_DRAW_REWARD=0` restores the old
/// behaviour for an ablation.
static PPO_DRAW_REWARD: LazyLock<f32> = LazyLock::new(|| {
    std::env::var("PPO_DRAW_REWARD")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|d: &f32| d.is_finite() && *d >= -1.0 && *d <= 1.0)
        .unwrap_or(-0.5)
});

/// Per-success dense shaping coefficient, paid to the seat that placed the
/// Live into its success zone and charged to the seat that conceded it.
///
/// WHY: terminal-only reward is not just sparse here, it is *flat*. Measured
/// in mirror self-play on an untrained policy, decisive games are the
/// exception, not the rule — the draw rate runs 100% at eps<=0.25 and still
/// 65% under fully random play — and every one of those games carries the
/// same terminal value. An agent that has never placed a single success cannot
/// tell "I did nothing for eighty steps" from "I was one placement short", so
/// PPO's advantage is a constant and the update is a no-op (measured:
/// pg_loss 7e-4 on an 80-game corpus, and the draw rate did not move by one
/// game).
///
/// Placing a success is the game's actual win condition (three of them), so
/// the potential is the success-zone differential and the shaped reward is its
/// per-decision delta — potential-based shaping, which leaves the optimal
/// policy unchanged while making progress visible from the first game.
///
/// `PPO_SHAPE_COEF=0` disables it for an ablation.
static PPO_SHAPE_COEF: LazyLock<f32> = LazyLock::new(|| {
    std::env::var("PPO_SHAPE_COEF")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|c: &f32| c.is_finite() && *c >= 0.0 && *c <= 1.0)
        .unwrap_or(0.25)
});

/// Interventional value corpus: with this probability, replace the teacher's
/// Main-phase action in `PPO_VALUE_BEHAVIOR` mode with a uniformly sampled
/// admissible action. The recorded state still gets the realised game outcome,
/// so the label is no longer confounded with "what v15 would have played here"
/// (the failure mode of the offline self-play regression). Default 0 keeps
/// every existing corpus byte-identical.
static PPO_VALUE_EPS: LazyLock<f64> = LazyLock::new(|| {
    std::env::var("PPO_VALUE_EPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|e: &f64| e.is_finite() && (0.0..=1.0).contains(e))
        .unwrap_or(0.0)
});

/// `1` lets the policy own mulligan and live-set (now ON by default because
/// `monotonic_window_mask` eliminates toggle loops with zero extra forwards).
/// Set `PPO_NET_SETUP=0` to revert mulligan to the heuristic bot for ablation.
static PPO_NET_SETUP: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("PPO_NET_SETUP").map_or(true, |v| v != "0")
});

/// `1` picks the argmax admissible action instead of sampling from softmax.
/// For greedy benchmark gating only — never enable during PPO collection.
static PPO_GREEDY: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("PPO_GREEDY").is_some_and(|v| v != "0")
});

/// Distil v7's public-info live-card-set solver into the network. When set,
/// learner-seat LiveCardSet decisions are chosen by `choose_live_set_v7` and
/// recorded as one-hot search targets. The exported policy stays fully neural;
/// the teacher is used only while collecting trajectories.
static PPO_LIVESET_TEACHER: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("PPO_LIVESET_TEACHER").is_some_and(|v| v != "0")
});

/// Diagnostic: how many decisions the network actually took. If this is 0 the
/// collected corpus does not depend on the policy at all.
static NET_DECISIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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
// v7 appends one u64 per step: the action mask the behaviour policy was
// sampled under (see `toggle_mask`). Without it the corpus is unreproducible.
// v8 appends per-step Gumbel-PUCT search target policy & root value
// (optional: `has_search_pi: u8`; if `1`: `search_value: f32` + `n_actions` f32s).
const TRAJECTORY_VERSION: u32 = 8;

/// No mask: every legal action was sampled.
const MASK_NONE: u64 = u64::MAX;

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
    /// Dense shaping accumulated by the decision that produced this step
    /// (`PPO_SHAPE_COEF`, see the static). Computed at game end as the
    /// telescoping potential delta `Phi(s_next) - Phi(s_cur)` per seat, and
    /// added to the terminal outcome on the seat's final step.
    shaped: f32,
    /// Success-zone differential (`my_success - opp_success`) for `seat`
    /// immediately before this decision was executed.
    phi_before: i32,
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
    // v7: bit i set = action i was admissible when this step was sampled.
    // `MASK_NONE` = all admissible. Only toggle windows (mulligan, live-set)
    // restrict the set; everything else is unmasked. Stored rather than
    // recomputed because the mask is a function of the OLD weights' scores -
    // the trainer cannot rebuild it without replaying the engine.
    mask: u64,
    // v6: train-time-only oracle block (Suphx guiding) - the net's embedding
    // summary of the opponent's ACTUAL hand at this step. Written into the
    // trajectory, consumed by the trainer behind an annealed dropout mask,
    // never exported.
    oracle: Vec<f32>,
    // v8: improved Gumbel-PUCT root distribution (`n_actions` floats) and root Q.
    search_policy: Option<Vec<f32>>,
    search_value: f32,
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
    weights: Vec<f64>,
}

fn load_league_weights(path: &str) -> std::collections::HashMap<String, f64> {
    let mut map = std::collections::HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let Some(w_str) = parts.next() else { continue };
        if let Ok(w) = w_str.parse::<f64>() {
            if w.is_finite() && w >= 0.0 {
                map.insert(name.to_string(), w);
            }
        }
    }
    map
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
        let pfsp_map = std::env::var("PPO_LEAGUE_WEIGHTS")
            .ok()
            .filter(|p| !p.is_empty())
            .map(|p| load_league_weights(&p))
            .unwrap_or_default();
        let mut archive = Vec::new();
        let mut weights = Vec::new();
        for p in paths {
            let mut net = PolicyNet::new();
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            match net.load_weights(p.to_str().unwrap_or_default()) {
                Ok(()) => {
                    let w = pfsp_map.get(&name).copied().unwrap_or(1.0);
                    weights.push(w);
                    archive.push((name, net));
                }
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
        Self { archive, weights }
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
                    LeagueSlot::Checkpoint if !self.archive.is_empty() => {
                        let wsum: f64 = self.weights.iter().sum();
                        let picked = if wsum > 0.0 && wsum.is_finite() {
                            let mut r: f64 = rng.gen::<f64>() * wsum;
                            let mut idx = self.archive.len() - 1;
                            for (i, &w) in self.weights.iter().enumerate() {
                                if r < w {
                                    idx = i;
                                    break;
                                }
                                r -= w;
                            }
                            idx
                        } else {
                            rng.gen_range(0..self.archive.len())
                        };
                        (slot, Some(picked))
                    }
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
    let mask = monotonic_window_mask(actions);
    let adm = admissible_indices(actions.len(), mask);
    if adm.len() <= 1 {
        return actions[adm.first().copied().unwrap_or(0)].clone();
    }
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
    let idx = if *PPO_GREEDY {
        adm.iter()
            .copied()
            .max_by(|&a, &b| logits[a].total_cmp(&logits[b]))
            .unwrap_or(0)
    } else {
        let probs = if mask == MASK_NONE {
            softmax(&logits)
        } else {
            masked_softmax(&logits, mask)
        };
        sample_from_probs(&probs, rng)
    };
    actions[idx.min(actions.len() - 1)].clone()
}

/// Does this action end a toggle window (mulligan / live-set)?
fn terminal_action(a: &game_setup::Action) -> bool {
    matches!(
        a.action_type,
        game_setup::ActionType::ConfirmMulligan
            | game_setup::ActionType::SkipMulligan
            | game_setup::ActionType::ConfirmLiveCardSet
            | game_setup::ActionType::FinishLiveCardSet
            | game_setup::ActionType::SkipLiveCardSet
    )
}

/// True for toggle actions that UNDO a previous selection in mulligan or
/// live-set. Masking these out makes every selection window strictly monotone
/// (each non-terminal step adds one card, so the window is guaranteed to
/// terminate in at most `hand_size + 1` steps with zero cycling and zero extra
/// state clones / forward passes).
fn is_deselect_action(a: &game_setup::Action) -> bool {
    matches!(
        a.action_type,
        game_setup::ActionType::SelectMulligan | game_setup::ActionType::SelectLiveCard
    ) && a.selected == Some(true)
}

/// How many toggles a window may take before the terminating action is forced.
///
/// Safety backstop on top of `monotonic_window_mask`: monotonic selection
/// terminates in <= 4 steps for live-set and <= hand_size + 1 for mulligan, so
/// this cap should never trigger under normal play, while still preventing any
/// unforeseen toggle phase from looping.
const MAX_WINDOW_STEPS: u32 = 16;

/// Monotonic admissibility mask for toggle windows (mulligan / live-set), or
/// `MASK_NONE` outside toggle windows.
///
/// Keeps every terminating action plus every not-yet-selected card toggle, and
/// masks out deselect toggles (`selected == Some(true)`). Stored in the v7
/// trajectory so the torch trainer applies the identical mask for parity,
/// log-prob, and entropy.
fn monotonic_window_mask(actions: &[game_setup::Action]) -> u64 {
    if !actions.iter().any(terminal_action) || actions.len() > 64 {
        return MASK_NONE;
    }
    let mut mask = 0u64;
    for (i, a) in actions.iter().enumerate() {
        if !is_deselect_action(a) {
            mask |= 1u64 << i;
        }
    }
    if mask == 0 {
        MASK_NONE
    } else {
        mask
    }
}

fn admissible_indices(len: usize, mask: u64) -> Vec<usize> {
    if mask == MASK_NONE {
        (0..len).collect()
    } else {
        (0..len)
            .filter(|&i| i < 64 && (mask & (1u64 << i)) != 0)
            .collect()
    }
}

/// Softmax restricted to `mask`, renormalised. Falls back to the unmasked
/// distribution if the mask admits nothing (should not happen: the terminal
/// action is always kept).
fn masked_softmax(logits: &[f32], mask: u64) -> Vec<f32> {
    let keep: Vec<bool> = (0..logits.len())
        .map(|i| i < 64 && mask & (1 << i) != 0)
        .collect();
    let masked: Vec<f32> = logits
        .iter()
        .zip(&keep)
        .map(|(&l, &k)| if k { l } else { f32::NEG_INFINITY })
        .collect();
    let max = masked.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if !max.is_finite() {
        return softmax(logits);
    }
    let exps: Vec<f32> = masked.iter().map(|&l| (l - max).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return softmax(logits);
    }
    exps.iter().map(|e| e / sum).collect()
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
    opp_policy: Option<&'a PolicyNet>,
    network: &'a PolicyNet,
    mix: &'a [(LeagueSlot, f64); 4],
    search_cfg: Option<NeuralSearchConfig>,
    imitation: bool,
    /// Phase-2 value corpus: both seats are rule-based bots, and we record only
    /// the alternating "teacher" seat's Main-phase states. The network is NOT
    /// used to generate these trajectories; it only supplies the encoder that
    /// makes the corpus readable by `value_train`.
    value_behavior: Option<BotKind>,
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
    opp_member_idx: Option<usize>,
    net_wins: bool,
    net_loss: bool,
    p1_win: bool,
    /// Neither seat reached three successes. Counted separately from wins and
    /// losses because with terminal-only reward a draw is the difference
    /// between "PPO has a gradient" and "PPO is a no-op" — see
    /// `PPO_DRAW_REWARD`.
    draw: bool,
    /// The reward the learner's seat actually carried into the corpus
    /// (+1 win / -1 loss / `PPO_DRAW_REWARD`), so a run reports the reward
    /// distribution it trained on rather than making it inferable only by
    /// parsing the binary.
    terminal_reward: f32,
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

    // WHICH SEAT THE LEARNER PLAYS, decided once per game.
    //
    // Against a fixed opponent the learner can only sit in one seat, and that
    // seat used to be chosen by `PPO_SEATS` — whose default (2) meant "record
    // both seats", i.e. the net played BOTH and the fixed opponent never acted.
    // `PPO_OPP_BOT=v7` was therefore a mirror with a v7 label: measured on the
    // same seed, the default collected 113 seat-0 + 131 seat-1 learner steps
    // while `PPO_SEATS=1` collected 0 + 79. No run in this project has ever
    // actually played v7.
    //
    // The seat now alternates per game. A learner stuck in one seat cannot
    // learn the other, and this matchup is strongly seat-dependent — the
    // trained net wins 34% as first attacker and 12% as second — so training
    // one seat and evaluating both would understate the policy and train half
    // the game.
    let learner_seat: Option<u8> = if ctx.value_behavior.is_some() {
        // Value targets belong to one seat per game. Alternating removes the
        // first/second-attacker bias that a fixed learner seat would bake into
        // the leaf.
        Some((game_idx % 2) as u8)
    } else if ctx.imitation {
        // Record both seats' teacher decisions so BC learns both first- and
        // second-attacker play at 2x data efficiency.
        None
    } else if ctx.league.is_some() || ctx.opp_policy.is_some() {
        // Alternate seats so the learner trains and gates equally as first and
        // second attacker (RPS is hardcoded so seat 1 always takes second).
        Some((game_idx % 2) as u8)
    } else if ctx.mirror {
        // Pure self-play: both seats are the network.
        None
    } else if ctx.opponent_present {
        Some((game_idx % 2) as u8)
    } else {
        // No opponent engaged at all: nobody else can act, so the net takes
        // both seats (this is the pre-league behaviour).
        None
    };

    let (mut gs, plan_p1, plan_p2) = {
        let _t = SegTimer::start(Seg::Setup);
        let gs = setup_game(ctx.db, ctx.t1, ctx.t2);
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
    // Toggle-window bound (see MAX_WINDOW_STEPS).
    //
    // A live-set/mulligan window is a set choice wearing a sequence of
    // mutually-undoing `[x] card` / `[ ] card` buttons, so a policy can flip
    // forever and never confirm. It used to be bounded by `toggle_mask`, which
    // restricted the softmax to "toggles that strictly improve the net's own
    // Confirm score". That terminates by construction and makes the recorded
    // log-prob WRONG: the trainer recomputes an UNMASKED softmax, so every
    // masked step disagreed with its own recording. Measured on a 40-game
    // corpus: 1453 of 6437 steps recorded logp exactly 0.0 (a one-hot mask)
    // against a recomputed -37.3, giving parity |dlogp| mean 6.14 against a
    // 0.03 gate. The gate is fail-closed, so no cycle ever trained and every
    // checkpoint on disk was the untouched Xavier init. The 4984 unmasked steps
    // of that same corpus matched at 1.2e-3, i.e. the port was fine and the
    // mask alone was the poison.
    //
    // A hard bound is the fix: the distribution stays the plain softmax (so the
    // recording is reproducible and the gradient is honest), and termination is
    // guaranteed by the counter rather than by the policy.
    let mut window_key: Option<(bool, u8, u8)> = None;
    let mut window_steps: u32 = 0;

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

        // The learner's seat is decided per game (see `learner_seat` at the
        // top of this function), not from the environment.
        let net_seat: Option<u8> = learner_seat;
        let both_mirror_seats = !ctx.imitation
            && ctx.opp_policy.is_none()
            && ctx.league.is_some()
            && slot == LeagueSlot::SelfPlay;
        let seat_is_learner = match net_seat {
            None => true,
            Some(s) => me == s,
        };
        let should_record = if ctx.value_behavior.is_some() {
            seat_is_learner
        } else {
            !ctx.imitation && (both_mirror_seats || seat_is_learner)
        };

        let me_is_net = both_mirror_seats || seat_is_learner;
        let mulligan = matches!(
            gs.current_phase,
            rabuka_engine::game_state::Phase::MulliganFirstAttacker
                | rabuka_engine::game_state::Phase::MulliganSecondAttacker
        );
        let live_set = matches!(
            gs.current_phase,
            rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker
                | rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker
        );

        let mut recorded = false;
        // SETUP PHASES BELONG TO THE STRATEGY, NOT TO THE POLICY.
        //
        // v6 handed mulligan and live-set to the net on the theory that more
        // recorded decisions means more learning. Measured, it is the single
        // most damaging decision in this file: an untrained policy cannot
        // complete the live-set phase. It re-selects the same Live, the state
        // hash repeats, Rule 12-1 fires, and the game ends 0-0 AT TURN 1 —
        // 8/8 games against v7, 20/20 in mirror, and 100/100 in the recorded
        // v6 corpora, whose "40 steps per game" is exactly this collapse and
        // not a short game.
        //
        // The consequence is that no reward design can work: with every game
        // ending before the first Main phase, no success is ever placed
        // (measured mean_shaped = 0.000 over 20 games), so win, loss, draw and
        // every intermediate outcome are indistinguishable and PPO's gradient
        // is a constant. That is the real cause of "it doesn't improve or
        // really do anything" — not the opponent mixture, and not the learning
        // rate.
        //
        // `choose_opponent_action` already routes these phases to
        // `BotKind::choose_mulligan` / `choose_live_set`, which is the same
        // rules-level setup routine the arena and the human UI use, for BOTH
        // seats — so it confers no side an advantage and teaches the policy
        // nothing about v7's strategy. Every Main-phase decision remains the
        // policy's own. `PPO_NET_SETUP=1` restores the v6 behaviour for an
        // ablation.
        // The live-set window is now the NET'S, unconditionally. It is the
        // decision that converts a board into a point, and a policy that never
        // makes it can never learn that developing the board wins games.
        //
        // Termination is a hard step bound (MAX_WINDOW_STEPS), not a mask on
        // the policy's distribution - a mask makes the recorded log-prob
        // unreproducible and the parity gate then rejects the corpus forever.
        // See the `window_key` comment at the top of this function.
        let net_setup = *PPO_NET_SETUP;
        // Window bookkeeping. A window is keyed by (kind, turn, seat): every
        // toggle returns to the same key, so the counter measures this window
        // and nothing else.
        let is_window = live_set || (mulligan && net_setup);
        if is_window {
            let key = (mulligan, gs.turn_number, me);
            if window_key != Some(key) {
                window_key = Some(key);
                window_steps = 0;
            }
        } else {
            window_key = None;
        }
        let force_confirm = is_window && window_steps >= MAX_WINDOW_STEPS;
        if is_window {
            window_steps += 1;
        }
        let structural = (!net_setup && mulligan)
            || matches!(
                gs.current_phase,
                rabuka_engine::game_state::Phase::RockPaperScissors
                    | rabuka_engine::game_state::Phase::ChooseFirstAttacker
            );
        let action = if force_confirm {
            // Forced by the bound, not chosen: taken outside the policy and
            // never recorded, so no step carries a fabricated log-prob.
            actions
                .iter()
                .find(|a| terminal_action(a))
                .cloned()
                .unwrap_or_else(|| actions[0].clone())
        } else if structural {
            let _t = SegTimer::start(Seg::Opp);
            choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
        } else if let Some(teacher_kind) = ctx.value_behavior {
            // Phase 2: both seats are rule-based bots. Only the teacher seat's
            // Main-phase positions enter the corpus, because those are the
            // states `evaluate_end_of_main` prices. Opponent decisions still
            // run through the real BotKind so the outcome is attributable.
            let kind = if me_is_net { teacher_kind } else { ctx.opp_kind };
            let mut target = {
                let _t = SegTimer::start(Seg::Opp);
                choose_opponent_action(&gs, &actions, me, plan, kind)
            };
            // Interventional arm: break the teacher's correlation between the
            // state and the action that generated the label. Sampling only
            // from the admissible set keeps toggle loops out of the corpus.
            let eps = *PPO_VALUE_EPS;
            if me_is_net
                && eps > 0.0
                && gs.current_phase == rabuka_engine::game_state::Phase::Main
                && rng.gen::<f64>() < eps
            {
                let adm = admissible_indices(actions.len(), monotonic_window_mask(&actions));
                if adm.len() > 1 {
                    let pick = adm[rng.gen_range(0..adm.len())];
                    target = actions[pick].clone();
                }
            }
            let idx = action_index(&actions, &target).min(actions.len().saturating_sub(1));
            let record_main = me_is_net
                && gs.current_phase == rabuka_engine::game_state::Phase::Main
                && actions.len() > 1;
            if record_main {
                let mask = monotonic_window_mask(&actions);
                let adm = admissible_indices(actions.len(), mask);
                let idx_admissible =
                    mask == MASK_NONE || (idx < 64 && (mask & (1u64 << idx)) != 0);
                if adm.len() > 1 && idx_admissible {
                    let (enc_state, action_encs) = {
                        let _t = SegTimer::start(Seg::Obs);
                        let obs = PublicObservation::from_state(&gs, me);
                        let enc_state = ctx.network.encode_state(&obs);
                        let action_encs = actions
                            .iter()
                            .map(|a| ActionEncoding::from_action(a, &obs))
                            .collect();
                        (enc_state, action_encs)
                    };
                    let phi_before = gs.seat_player(me).success_live_card_zone.cards.len() as i32
                        - gs.seat_player(1 - me).success_live_card_zone.cards.len() as i32;
                    trajectory.push(Step {
                        state_flat: enc_state.flatten(),
                        actions: action_encs,
                        chosen_idx: idx as u16,
                        old_log_prob: 0.0,
                        old_value: 0.0,
                        reward: 0.0,
                        shaped: 0.0,
                        phi_before,
                        done: false,
                        seat: me,
                        opp_next_type: 255,
                        mask,
                        oracle: ctx
                            .network
                            .oracle_features(&gs.seat_player(1 - me).hand.cards),
                        search_policy: None,
                        search_value: 0.0,
                    });
                    recorded = true;
                }
            }
            target
        } else if should_record && !ctx.imitation && actions.len() > 1 {
            // Monotonic window mask: forbids deselect toggles in mulligan and
            // live-set so selection is strictly progressive and terminates in
            // <= hand_size + 1 steps with zero extra forward passes. If only
            // one admissible action remains (e.g. Confirm after 3 selections),
            // take it without recording a zero-gradient one-hot step.
            let mask = monotonic_window_mask(&actions);
            let adm = admissible_indices(actions.len(), mask);
            if adm.len() <= 1 {
                actions[adm.first().copied().unwrap_or(0)].clone()
            } else {
                NET_DECISIONS.fetch_add(1, Ordering::Relaxed);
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
                if std::env::var_os("PPO_DUMP_LOGITS").is_some() && actions.len() > 3 {
                    eprintln!(
                        "LOGITS n={} {:?}",
                        actions.len(),
                        logits.iter().take(6).map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<_>>()
                    );
                }
                let probs = if mask == MASK_NONE {
                    softmax(&logits)
                } else {
                    masked_softmax(&logits, mask)
                };
                // Was std::env::var("PPO_EPS") per decision - see PPO_EPS above.
                let eps: f32 = *PPO_EPS;
                let (chosen_idx, log_prob, search_policy, search_value) =
                    if live_set && *PPO_LIVESET_TEACHER && actions.len() > 1 {
                        // Distil v7's purpose-built public-info live-set solver
                        // into the network. v7 emits ONE toggle toward its
                        // desired subset from the current state; we record that
                        // as both the executed action and a one-hot search
                        // target, so train_ppo's policy CE learns the choice.
                        // Nothing is exported: the deployed policy stays neural.
                        let target = {
                            let _t = SegTimer::start(Seg::Opp);
                            strategy_v7::choose_live_set_v7(&gs, &actions, &gs.card_database)
                        };
                        let idx = action_index(&actions, &target);
                        let mut onehot = vec![0.0f32; actions.len()];
                        onehot[idx] = 1.0;
                        (
                            idx,
                            (probs[idx] + 1e-10).ln(),
                            Some(onehot),
                            0.0,
                        )
                    } else if let Some(ref scfg) = ctx.search_cfg {
                        let step_seed = rng.gen::<u64>();
                        let sres = {
                            let _t = SegTimer::start(Seg::Net);
                            search_decision(ctx.network, &gs, &actions, me, scfg, step_seed)
                        };
                        let idx = sres.chosen_idx.min(actions.len() - 1);
                        (
                            idx,
                            (probs[idx] + 1e-10).ln(),
                            Some(sres.target_policy),
                            sres.root_value,
                        )
                    } else if *PPO_GREEDY {
                        let idx = adm
                            .iter()
                            .copied()
                            .max_by(|&a, &b| logits[a].total_cmp(&logits[b]))
                            .unwrap_or(0);
                        (idx, (probs[idx] + 1e-10).ln(), None, 0.0)
                    } else if eps > 0.0 && rng.gen::<f32>() < eps {
                        let idx = adm[rng.gen_range(0..adm.len())];
                        let behavior_prob = (1.0 - eps) * probs[idx] + eps / adm.len() as f32;
                        (idx, behavior_prob.max(1e-10).ln(), None, 0.0)
                    } else {
                        let idx = sample_from_probs(&probs, &mut rng);
                        (idx, (probs[idx] + 1e-10).ln(), None, 0.0)
                    };
                let phi_before = gs.seat_player(me).success_live_card_zone.cards.len() as i32
                    - gs.seat_player(1 - me).success_live_card_zone.cards.len() as i32;
                trajectory.push(Step {
                    state_flat: enc_state.flatten(),
                    actions: action_encs,
                    chosen_idx: chosen_idx as u16,
                    old_log_prob: log_prob,
                    old_value: value,
                    reward: 0.0,
                    shaped: 0.0,
                    phi_before,
                    done: false,
                    seat: me,
                    opp_next_type: 255,
                    mask,
                    oracle: ctx
                        .network
                        .oracle_features(&gs.seat_player(1 - me).hand.cards),
                    search_policy,
                    search_value,
                });
                recorded = true;
                actions[chosen_idx].clone()
            }
        } else if ctx.imitation {
            if actions.len() <= 1 {
                actions[0].clone()
            } else {
                let target = {
                    let _t = SegTimer::start(Seg::Opp);
                    choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
                };
                let idx = action_index(&actions, &target);
                let mask = monotonic_window_mask(&actions);
                let adm = admissible_indices(actions.len(), mask);
                let idx_admissible =
                    mask == MASK_NONE || (idx < 64 && (mask & (1u64 << idx)) != 0);
                if adm.len() > 1 && idx_admissible {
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
                    let phi_before = gs.seat_player(me).success_live_card_zone.cards.len() as i32
                        - gs.seat_player(1 - me).success_live_card_zone.cards.len() as i32;
                    trajectory.push(Step {
                        state_flat: enc_state.flatten(),
                        actions: action_encs,
                        chosen_idx: idx as u16,
                        old_log_prob: 0.0,
                        old_value: 0.0,
                        reward: 0.0,
                        shaped: 0.0,
                        phi_before,
                        done: false,
                        seat: me,
                        opp_next_type: 255,
                        mask,
                        oracle: ctx
                            .network
                            .oracle_features(&gs.seat_player(1 - me).hand.cards),
                        search_policy: None,
                        search_value: 0.0,
                    });
                    recorded = true;
                }
                actions[idx].clone()
            }
        } else if ctx.opponent_present {
            // The net seat reaching here means a forced single-action decision
            // (len <= 1) - take it, nothing to learn.
            if me_is_net {
                actions[0].clone()
            } else if let Some(opp_net) = ctx.opp_policy {
                // Head-to-head against a fixed checkpoint: symmetric with the
                // learner (same phases, same monotonic window mask).
                net_sample_action(opp_net, &gs, &actions, me, &mut rng)
            } else {
                let net_opp = match (slot, member) {
                    (LeagueSlot::SelfPlay, _) => Some(ctx.network),
                    (LeagueSlot::Checkpoint, Some(i)) => {
                        ctx.league.and_then(|l| l.archive.get(i)).map(|(_, n)| n)
                    }
                    _ => None,
                };
                if let Some(opp_net) = net_opp {
                    if let Some(ref scfg) = ctx.search_cfg {
                        let sres = search_decision(opp_net, &gs, &actions, me, scfg, rng.gen::<u64>());
                        actions[sres.chosen_idx.min(actions.len() - 1)].clone()
                    } else {
                        net_sample_action(opp_net, &gs, &actions, me, &mut rng)
                    }
                } else if mulligan || live_set {
                    let _t = SegTimer::start(Seg::Opp);
                    choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
                } else if slot == LeagueSlot::Random {
                    let idx = rng.gen_range(0..actions.len());
                    actions[idx].clone()
                } else {
                    let _t = SegTimer::start(Seg::Opp);
                    choose_opponent_action(&gs, &actions, me, plan, ctx.opp_kind)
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

    // Win accounting follows the seat the learner actually occupied this game
    // (the seat alternates against a fixed opponent). This used to be a
    // per-run constant read from the environment, which disagreed with the
    // seat the decisions were recorded under.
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
    let p1_won = p1z >= 3 && p2z < 3;
    let p2_won = p2z >= 3 && p1z < 3;
    // Symmetric in the learner's seat. `net_loss` used to be
    // `net_p2 && p1z >= 3`, which silently dropped every game the learner lost
    // as first attacker — harmless while the learner only ever sat in one seat,
    // wrong the moment the seat alternates (it reported 6W/17L over 40 games
    // that were really 9W/31L).
    let (net_wins, net_loss) = match learner_seat {
        Some(1) => (p2_won, p1_won),
        // Seat 0, and the both-seats case, read the first-attacker result; a
        // loss is not attributable to the learner when it played both seats.
        _ => (p1_won, p2_won),
    };

    // v4 rewards are RAW (see TRAJECTORY_VERSION). Each seat's last recorded
    // step carries the game outcome signed by that seat, with `done` set.
    //
    // A non-decisive game (draw, or a stall with no winner) pays BOTH seats
    // `PPO_DRAW_REWARD` rather than 0: see the static's comment — a zero here
    // makes the whole self-play corpus reward-degenerate.
    let decisive_p1 = p1z >= 3 && p2z <= 2;
    let decisive_p2 = p2z >= 3 && p1z <= 2;
    let final_reward = if decisive_p1 {
        1.0f32
    } else if decisive_p2 {
        -1.0f32
    } else {
        *PPO_DRAW_REWARD
    };
    let sign_for = |seat: u8| if seat == 0 { 1.0f32 } else { -1.0f32 };
    let draw = !decisive_p1 && !decisive_p2;
    let coef = *PPO_SHAPE_COEF;
    let final_diff_p1 = p1z as i32 - p2z as i32;
    for step in trajectory.iter_mut() {
        step.shaped = 0.0;
        step.reward = 0.0;
        step.done = false;
    }
    for seat in 0..=1u8 {
        let seat_indices: Vec<usize> = trajectory
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.seat == seat).then_some(i))
            .collect();
        if seat_indices.is_empty() {
            continue;
        }
        let end_phi = if seat == 0 {
            final_diff_p1
        } else {
            -final_diff_p1
        };
        if coef > 0.0 {
            for w in seat_indices.windows(2) {
                let delta = trajectory[w[1]].phi_before - trajectory[w[0]].phi_before;
                if delta != 0 {
                    let sh = coef * delta as f32;
                    trajectory[w[0]].shaped = sh;
                    trajectory[w[0]].reward = sh;
                }
            }
            let last = *seat_indices.last().unwrap();
            let delta = end_phi - trajectory[last].phi_before;
            if delta != 0 {
                let sh = coef * delta as f32;
                trajectory[last].shaped = sh;
                trajectory[last].reward = sh;
            }
        }
        let last = *seat_indices.last().unwrap();
        let term = if draw {
            *PPO_DRAW_REWARD
        } else {
            final_reward * sign_for(seat)
        };
        // ADD terminal outcome to the final step's shaping instead of
        // overwriting it, so the deciding placement keeps its shaping credit.
        trajectory[last].reward += term;
        trajectory[last].done = true;
    }

    GameOutput {
        trajectory,
        slot,
        opp_member_idx: if slot == LeagueSlot::Checkpoint {
            member
        } else {
            None
        },
        net_wins,
        net_loss,
        p1_win: p1_won,
        draw,
        // From the LEARNER's seat, not from P1's. With the seat alternating,
        // a P1-perspective number averages +1 and -1 into a meaningless 0.
        terminal_reward: if draw {
            *PPO_DRAW_REWARD
        } else {
            match learner_seat {
                Some(1) => -final_reward,
                _ => final_reward,
            }
        },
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
    let _rng = rand::rngs::StdRng::seed_from_u64(ppo_seed);
    let behavior = std::env::var("PPO_BEHAVIOR").ok();
    let imitation = matches!(behavior.as_deref(), Some("v7" | "v8" | "teacher"));
    // Phase 2 value collection. This is deliberately a SEPARATE knob from
    // `PPO_BEHAVIOR`: BC imitation records both seats of one teacher, while a
    // value corpus needs one teacher seat against a fixed sparring partner so
    // the terminal outcome is decisive and attributable.
    let value_name = std::env::var("PPO_VALUE_BEHAVIOR").ok();
    let value_behavior = value_name.as_deref().map(|name| {
        assert!(
            BotKind::ALL.contains(&name),
            "PPO_VALUE_BEHAVIOR={name}: unknown bot; one of {:?}",
            BotKind::ALL
        );
        BotKind::parse(name)
    });
    if let Some(kind) = value_behavior {
        assert_eq!(
            *PPO_DRAW_REWARD, 0.0,
            "value collection requires PPO_DRAW_REWARD=0 (draws must target 0, not -1)"
        );
        assert_eq!(
            *PPO_SHAPE_COEF, 0.0,
            "value collection requires PPO_SHAPE_COEF=0 (final reward must be the raw outcome)"
        );
        eprintln!(
            "PPO value corpus: teacher={} (alternating seat), opponent from PPO_OPP_BOT",
            kind.name()
        );
    }
    let opponent_v7 = std::env::var("PPO_OPPONENT").is_ok_and(|value| value == "v7");
    // The opponent is either the ladder bot, or - when `PPO_OPP_BOT=mirror` /
    // unset and no opponent is requested - nobody (pure self-play).
    let opp_name = std::env::var("PPO_OPP_BOT").unwrap_or_else(|_| {
        if value_behavior.is_some() {
            // The gate is against v8, so generate the states the leaf will be
            // scored on instead of states from a different matchup.
            "v8".to_string()
        } else if matches!(behavior.as_deref(), Some("v7" | "v8")) {
            behavior.clone().unwrap()
        } else {
            "v7".to_string()
        }
    });
    let mirror = opp_name == "mirror" || opp_name == "self";
    let opp_kind = if std::env::var_os("PPO_OPP_BOT").is_some() {
        ladder_opponent()
    } else if value_behavior.is_some() {
        BotKind::V8
    } else if matches!(behavior.as_deref(), Some("v7" | "v8")) {
        BotKind::parse(&opp_name)
    } else {
        BotKind::V7
    };
    let search_cfg = if imitation {
        None
    } else {
        search_collect_config()
    };
    if let Some(ref scfg) = search_cfg {
        eprintln!(
            "PPO search-collect: worlds={} sims={} topk={} depth={}",
            scfg.worlds, scfg.sims, scfg.max_considered, scfg.max_depth
        );
    }
    // `PPO_LEAGUE=<dir>` turns the fixed opponent into a mixture drawn per game
    // (see the league block above). Unset means the old single-opponent path,
    // unchanged.
    let mut league = std::env::var("PPO_LEAGUE").ok().map(|dir| {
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
    let mut opp_policy = std::env::var("PPO_OPP_POLICY").ok().filter(|p| !p.is_empty()).map(|path| {
        let mut net = PolicyNet::new();
        net.load_weights(&path)
            .unwrap_or_else(|e| panic!("PPO_OPP_POLICY={path}: {e}"));
        eprintln!("PPO opponent policy loaded from {path}");
        net
    });
    // A ladder rung must always be present: `PPO_OPP_BOT=v1` means "beat v1",
    // so the opponent seat is filled whether or not `PPO_OPPONENT` was set.
    let opponent_present = league.is_some()
        || opp_policy.is_some()
        || value_behavior.is_some()
        || (!mirror && (opponent_v7 || std::env::var_os("PPO_OPP_BOT").is_some()));
    if std::env::var_os("PPO_REQUIRE_OPP").is_some_and(|v| v != "0") && !opponent_present {
        panic!("PPO_REQUIRE_OPP is set but no opponent was configured (refusing silent mirror)");
    }
    eprintln!(
        "PPO opponent: {} (mirror={}, opp_policy={}, engaged={})",
        opp_name,
        mirror,
        opp_policy.is_some(),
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
    if network.card_attrs.iter().all(|&x| x == 0.0) {
        network.attach_card_db(&db);
    }
    if let Some(ref mut opp) = opp_policy {
        if opp.card_attrs.iter().all(|&x| x == 0.0) {
            opp.attach_card_db(&db);
        }
    }
    if let Some(ref mut lg) = league {
        for (_, net) in &mut lg.archive {
            if net.card_attrs.iter().all(|&x| x == 0.0) {
                net.attach_card_db(&db);
            }
        }
    }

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
    let archive_len = league.as_ref().map_or(0, |l| l.archive.len());
    let mut member_games = vec![0u32; archive_len];
    let mut member_wins = vec![0u32; archive_len];
    let mut net_wins_total = 0u32;
    let mut net_losses_total = 0u32;
    // Draw count and the summed learner reward. Reported because a corpus that
    // is 100% draws with a zero draw reward carries no signal at all, and the
    // old Done line could not distinguish that from a corpus of close losses.
    let mut draw_games = 0u32;
    let mut reward_sum = 0f64;
    let mut shaped_sum = 0f64;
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
        opp_policy: opp_policy.as_ref(),
        network: &network,
        mix: &mix,
        search_cfg,
        imitation,
        value_behavior,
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
        } else if o.net_loss {
            net_losses_total += 1;
        }
        if let Some(mi) = o.opp_member_idx {
            if mi < member_games.len() {
                member_games[mi] += 1;
                if o.net_wins {
                    member_wins[mi] += 1;
                }
            }
        }
        if o.p1_win {
            p1_wins += 1;
        }
        if o.draw {
            draw_games += 1;
        }
        reward_sum += f64::from(o.terminal_reward);
        shaped_sum += o.trajectory.iter().map(|s| f64::from(s.shaped)).sum::<f64>();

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
            // v7: the admissibility mask the step was sampled under.
            if TRAJECTORY_VERSION >= 7 {
                let _ = out.write_all(&step.mask.to_le_bytes());
            }
            // v6: the oracle block (train-time-only Suphx guiding features).
            if TRAJECTORY_VERSION >= 6 {
                debug_assert_eq!(step.oracle.len(), ORACLE_DIM);
                for &v in &step.oracle {
                    let _ = out.write_all(&v.to_le_bytes());
                }
            }
            // v8: improved Gumbel-PUCT search target policy & root value.
            if TRAJECTORY_VERSION >= 8 {
                if let Some(ref spi) = step.search_policy {
                    debug_assert_eq!(spi.len(), step.actions.len());
                    let _ = out.write_all(&[1u8]);
                    let _ = out.write_all(&step.search_value.to_le_bytes());
                    for &p in spi {
                        let _ = out.write_all(&p.to_le_bytes());
                    }
                } else {
                    let _ = out.write_all(&[0u8]);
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
    eprintln!("NET_DECISIONS={}", NET_DECISIONS.load(Ordering::Relaxed));
    eprintln!(
        "WCHECK w1_state[0]={:.6} card_embed[0]={:.6} b_policy={:.6} w_policy[0]={:.6}",
        network.w1_state.first().copied().unwrap_or(f32::NAN),
        network.card_embed.first().copied().unwrap_or(f32::NAN),
        network.b_policy,
        network.w_policy.first().copied().unwrap_or(f32::NAN),
    );
    eprintln!(
        "\nDone: {} games, {} steps, {:.0} steps/s, net_win_rate={:.3} ({}W/{}L), p1_wins={}, draws={}, mean_reward={:+.3}, mean_shaped={:+.3}, stalled_games={}",
        num_games,
        total_steps,
        total_steps as f64 / elapsed.max(0.001),
        (net_wins_total as f64 / (net_wins_total + net_losses_total).max(1) as f64),
        net_wins_total, net_losses_total,
        p1_wins,
        draw_games,
        reward_sum / num_games.max(1) as f64,
        shaped_sum / num_games.max(1) as f64,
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
        if let Some(ref lg) = league {
            for (i, (name, _)) in lg.archive.iter().enumerate() {
                if member_games[i] > 0 {
                    eprintln!(
                        "LEAGUE_MEMBER {} {} {}",
                        name, member_wins[i], member_games[i]
                    );
                }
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

fn az_env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(default)
}

fn az_env_f32(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(default)
}

fn search_collect_config() -> Option<NeuralSearchConfig> {
    if !std::env::var_os("PPO_SEARCH_COLLECT").is_some_and(|v| v != "0" && !v.is_empty()) {
        return None;
    }
    Some(NeuralSearchConfig {
        worlds: az_env_usize("AZ_WORLDS", 4),
        sims: az_env_usize("AZ_SIMS", 16),
        max_considered: az_env_usize("AZ_TOPK", 4),
        max_depth: az_env_usize("AZ_MAX_DEPTH", 14),
        target_temp: az_env_f32("AZ_TARGET_TEMP", 1.0),
        add_gumbel: true,
        ..NeuralSearchConfig::default()
    })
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
        "v10" => BotKind::V10,
        "v11" => BotKind::V11,
        "v12" => BotKind::V12,
        "v13" => BotKind::V13,
        "v14" => BotKind::V14,
        "v15" => BotKind::V15,
        "v16" => BotKind::V16,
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