//! Bot arena: run matchups between bot versions and random.
//!
//! Usage: cargo run --release --bin bot_arena -- [p1] [p2] [budget_secs] [deck]
//!   p1/p2: any name in bot::registry::BotKind::ALL (default: v2 random 10)
//!
//!   --batch PATH      JSON matchup batch whose decks are supplied AS DATA,
//!                     not filenames. Loads the card DB once and plays every
//!                     job in one process; prints one JSON result line per job.
//!                     See `run_batch_jobs` below for the file shape.
//!
//! How the run length is chosen — in order of preference:
//!   --games N        fixed count. Reproducible, pairs game-for-game, the only
//!                    form a paired significance test (--vs) accepts.
//!   --time SECS      wall-clock mode: run until SECS elapse and report how
//!                    many games that bought. Use it when a bot's speed is
//!                    unknown or when a sweep must not overrun; the count is
//!                    NOT reproducible, so it is a screening tool, not evidence.
//!   (positional 3)   the original spelling of --time, still supported.
//!
//! How a slow bot cannot wedge the run:
//!   --game-timeout S  per-game deadline (default 120s, ARENA_GAME_TIMEOUT
//!                    overrides). A game past the deadline ends as a timeout:
//!                    counted and reported as "game timeouts=", never read as
//!                    a result. Companion to the 600-iteration cap, which
//!                    bounds actions but not seconds.
//!
//! Parallelism:
//!   --jobs N          game lanes (default: ARENA_JOBS, else
//!                    available_parallelism, here 12). Each lane plays whole
//!                    games; the deal for game N is a pure function of
//!                    (--seed, N), every policy call is RNG-guarded, the
//!                    engine RNG is thread-local and re-seeded per game, and
//!                    the only caches (plan cache, weights) are content-
//!                    addressed or constant, so a parallel run is
//!                    BYTE-IDENTICAL to the sequential one - verified against
//!                    the recorded rung-1 numbers (234-166 / 214-186 at
//!                    --seed 11 --games 800). A game's record never depends on
//!                    which lane ran it or what ran before it there.
//!                    With lanes > 1 the nested per-decision rollout pools are
//!                    pinned to one thread (V9_JOBS=1 / V7_ISMCTS_JOBS=1)
//!                    unless already set: 12 lanes x 11 workers is 132
//!                    threads on 12 cores, and run_batch is documented (and
//!                    built) so the thread count changes speed only.
//!
//! Moved out of tests/test_modules/strategy_bot_test.rs  Ethis is a
//! benchmark/arena, not a unit test. Run it when you want numbers.

use rabuka_engine::bin_common::{fresh_database, load_deck};
use rabuka_engine::bot::{
    encoding::ActionEncoding, neural::PolicyNet, registry::BotKind, strategy_v7,
    strategy_v8, PublicObservation,
};
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::{GameResult, GameState, Phase};
use rabuka_engine::turn::TurnEngine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

type ArenaResult<T> = Result<T, Box<dyn std::error::Error>>;

/// How many turns of the development curve to report. Section 1 puts most
/// games between T5 and T8, and calls anything past T10 a sign that both
/// sides are failing checks rather than playing an archetype.
const CURVE_TURNS: usize = 11;

/// Total printed stage cost: the guides' own development metric (section 1,
/// "DERIVED QUANTIONS" / S1 cost curve).
fn stage_cost(p: &rabuka_engine::player::Player, db: &CardDatabase) -> i32 {
    p.stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .sum()
}

struct Options {
    p1: BotKind,
    p2: BotKind,
    /// `--mix kind=weight,...`: replace the p2 seat per game by a weighted
    /// league member (deterministic in the game index, so runs pair).
    mix: Option<Vec<(BotKind, f64)>>,
    budget: u64,
    /// Wall-clock mode. `Some` means "run for this many seconds and stop",
    /// which is how a slow bot is measured without first knowing how slow it
    /// is. Mutually exclusive with `games`: a fixed count is reproducible and
    /// pairs game-for-game, a clock is neither, and mixing them silently would
    /// let a partial run quote a paired significance test.
    time: Option<u64>,
    /// Per-game deadline in seconds. The action loop already caps iterations
    /// (600 per game, 200 per turn), which bounds LOOP count but not wall
    /// time: one pathological decision — a search with a bad budget against a
    /// wide action list — used to be able to run for hours inside a single
    /// game while the run's counters all read healthy. A game that hits this
    /// deadline ends as a timeout: it is counted, reported separately, and
    /// never read as a result. Default 120s (~25x the slowest measured game)
    /// so it only fires when something is actually wrong.
    game_timeout: u64,
    /// Whole-game lanes. 1 = the historical sequential loop; >1 = lanes that
    /// each play games independently, merged in game order afterwards. The
    /// parallel form is byte-identical (see the header): determinism here
    /// comes from the per-game pure deal, the RNG guard around every policy
    /// call, and content-addressed caches - not from scheduling.
    jobs: usize,
    games: Option<u32>,
    seed: u32,
    deck: String,
    audit: Option<PathBuf>,
    snapshots: Option<PathBuf>,
    compare: Option<PathBuf>,
    /// Per-game outcome log, so two runs on the same seed can be paired.
    outcomes: Option<PathBuf>,
    /// Record the per-decision score baseline and print the control-variate
    /// adjusted paired effect (AIVAT-style variance reduction).
    aivat: bool,
    /// Paired significance test of this run against a baseline outcome log.
    vs: Option<PathBuf>,
    /// Decklist for seat 2, so a matchup need not be a mirror.
    deck2: Option<String>,
    trace: bool,
    logs: bool,
    check_p: bool,
    env: Vec<(String, String)>,
    /// JSON batch of matchups whose decks are supplied as data, not filenames.
    /// One process loads the card DB once and plays every job in the file.
    batch: Option<PathBuf>,
    /// Random-draft conservation fuzzing: both seats get a fresh LEGAL
    /// deck (48 members + 12 lives, ≤4 copies per base number, default
    /// energies) sampled from the full card pool, deterministically
    /// derived from (--seed, game, seat). Exercises the whole corpus
    /// through the DecisionAudit conservation gate instead of ~20 cards
    /// from one decklist. Requires --games (fixed count).
    fuzz_decks: bool,
    /// A failure-recipe file written by a conservation-gate abort. Replays the
    /// recorded action sequence step by step and stops at the first decision
    /// where the invariant breaks — the minimized repro — or reports the
    /// earliest step where the recorded action is no longer legal (upstream
    /// behaviour moved) or the sequence completes cleanly (bug already fixed).
    replay: Option<PathBuf>,
}

impl Options {
    fn parse(args: &[String], env_games: Option<&str>) -> ArenaResult<Self> {
        let mut positional = Vec::new();
        let mut games = None;
        let mut time = None;
        let mut game_timeout = None;
        let mut jobs = None;
        let mut seed = 1u32;
        let mut audit = None;
        let mut snapshots = None;
        let mut compare = None;
        let mut outcomes = None;
        let mut aivat = false;
        let mut vs = None;
        let mut deck2 = None;
        let mut trace = false;
        let mut logs = false;
        let mut check_p = false;
        let mut fuzz_decks = false;
        let mut env: Vec<(String, String)> = Vec::new();
        let mut batch = None;
        let mut replay = None;
        let mut mix = None;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--trace" => trace = true,
                "--logs" => logs = true,
                // Sets `KEY=VALUE` in this process's environment before any
                // game runs. Repeatable.
                //
                // Every mechanism in this project is env-gated — `V8_MAX_LIVES`,
                // `V8_P_FIRST`, `V8_NO_JUNK`, `V8_CONTESTED_WIDE`, `V7_ROLLOUT`,
                // `V8_DEFICIT` and dozens more — and until now the only way to
                // reach one was to export it in the caller's shell. That makes
                // the project's whole ablation method unreproducible from the
                // command line and impossible to put in a script, and it is the
                // reason the exact command behind a recorded number is often
                // not the one recorded. The setting is part of the experiment,
                // so it belongs next to the experiment.
                //
                // A bare `--env KEY` sets it to `1`, which is the convention
                // every gate in the tree already uses (`var_os(...).is_some()`).
                "--env" => {
                    let value = args
                        .next()
                        .filter(|v| !v.starts_with("--"))
                        .ok_or_else(|| "missing KEY[=VALUE] for --env".to_string())?;
                    match value.split_once('=') {
                        Some((k, v)) => env.push((k.to_string(), v.to_string())),
                        None => env.push((value.to_string(), "1".to_string())),
                    }
                }
                // Turns on the per-check `V7CHK` / `V8CHK` lines. This exists
                // as a flag rather than only as the env var because the lines
                // are the only way to read the live-set decision, and a
                // diagnostic that can only be reached by exporting a variable
                // in the caller's shell is a diagnostic that stops being run.
                //
                // It is a DIAGNOSTIC mode and nothing produced under it is a
                // reportable number: the eprintln traffic perturbs allocation
                // layout, and `BOT_STRATEGY.md` section 8.4 records that this
                // changes outcomes. Use it to locate a cause, then leave it off
                // and measure the fix on a clean run.
                "--check-p" => check_p = true,
                "--aivat" => aivat = true,
                "--fuzz-decks" => fuzz_decks = true,
                "--games" | "--seed" | "--time" | "--game-timeout" | "--jobs" | "--audit"
                | "--snapshots" | "--compare" | "--outcomes" | "--vs" | "--deck2" | "--batch"
                | "--replay" | "--mix" => {
                    let value = args
                        .next()
                        .filter(|v| !v.starts_with("--"))
                        .ok_or_else(|| format!("missing value for {arg}"))?;
                    match arg.as_str() {
                        "--games" => games = Some(value.parse::<u32>()?),
                        "--time" => time = Some(value.parse::<u64>()?),
                        "--game-timeout" => game_timeout = Some(value.parse::<u64>()?),
                        "--jobs" => jobs = Some(value.parse::<usize>()?),
                        "--seed" => seed = value.parse::<u32>()?,
                        "--snapshots" => snapshots = Some(PathBuf::from(value)),
                        "--compare" => compare = Some(PathBuf::from(value)),
                        "--outcomes" => outcomes = Some(PathBuf::from(value)),
                        "--vs" => vs = Some(PathBuf::from(value)),
                        "--deck2" => deck2 = Some(value.clone()),
                        "--batch" => batch = Some(PathBuf::from(value)),
                        "--replay" => replay = Some(PathBuf::from(value)),
                        "--mix" => {
                            let mut members = Vec::new();
                            for part in value.split(',') {
                                let (name, weight) = part.split_once('=').ok_or_else(|| {
                                    format!("--mix wants kind=weight, got {part:?}")
                                })?;
                                if !BotKind::ALL.contains(&name) {
                                    return Err(format!(
                                        "unknown bot in --mix: {name}; expected {}",
                                        BotKind::ALL.join(", ")
                                    )
                                    .into());
                                }
                                let weight: f64 = weight.parse().map_err(|_| {
                                    format!("bad weight in --mix: {part:?}")
                                })?;
                                if !(weight >= 0.0) || !weight.is_finite() {
                                    return Err(
                                        format!("--mix weights must be finite and >= 0: {part:?}")
                                            .into(),
                                    );
                                }
                                members.push((BotKind::parse(name), weight));
                            }
                            if members.iter().all(|(_, w)| *w == 0.0) {
                                return Err("--mix needs at least one positive weight".into());
                            }
                            mix = Some(members);
                        }
                        _ => audit = Some(PathBuf::from(value)),
                    }
                }
                _ if arg.starts_with("--") => return Err(format!("unknown option: {arg}").into()),
                _ => positional.push(arg.as_str()),
            }
        }
        if positional.len() > 4 {
            return Err("expected [p1] [p2] [budget_secs] [deck]".into());
        }
        if games.is_none() {
            games = env_games.map(str::parse::<u32>).transpose()?;
        }
        // `--time` is the "I do not know how slow this bot is" mode. It is
        // incompatible with a fixed count because the two answer different
        // questions: the count is reproducible and pairs game-for-game, the
        // clock is neither. Erroring beats picking one silently.
        if time.is_some() && games.is_some() {
            return Err("--time and --games are mutually exclusive: a fixed count pairs, a clock does not".into());
        }
        if (games == Some(0) || time == Some(0) || seed == 0)
            || game_timeout == Some(0)
            || jobs == Some(0)
        {
            return Err("game count, seed, timeouts and jobs must be positive".into());
        }
        if (audit.is_some() || snapshots.is_some() || outcomes.is_some()) && games.is_none() {
            return Err(
                "--audit, --snapshots and --outcomes require --games N or ARENA_GAMES=N".into(),
            );
        }
        // A paired test is only meaningful on a fixed game count: in
        // wall-clock mode `n` differs between runs, the per-game joins stop
        // lining up, and every number produced is unreproducible.
        if vs.is_some() && games.is_none() {
            return Err("--vs requires a fixed --games N so the two runs pair game-for-game".into());
        }
        // Fuzz decks are generated per game up front, so they need the
        // fixed count; batch/replay/compare modes own deck selection
        // themselves and combining would silently ignore one of them.
        if fuzz_decks && games.is_none() {
            return Err("--fuzz-decks requires --games N (one seeded deck pair per game)".into());
        }
        if fuzz_decks && (batch.is_some() || replay.is_some() || compare.is_some()) {
            return Err("--fuzz-decks is incompatible with --batch/--replay/--compare".into());
        }
        if compare.is_some()
            && (audit.is_some()
                || snapshots.is_some()
                || outcomes.is_some()
                || vs.is_some()
                || !positional.is_empty()
                || trace
                || logs)
        {
            return Err("--compare PATH is a standalone exact-state diagnostic mode".into());
        }
        let parse_kind = |name: &str| -> ArenaResult<BotKind> {
            if !BotKind::ALL.contains(&name) {
                return Err(
                    format!("unknown bot: {name}; expected {}", BotKind::ALL.join(", ")).into(),
                );
            }
            Ok(BotKind::parse(name))
        };
        Ok(Self {
            p1: parse_kind(positional.first().copied().unwrap_or("v8"))?,
            p2: parse_kind(positional.get(1).copied().unwrap_or("random"))?,
            budget: positional
                .get(2)
                .map(|s| s.parse())
                .transpose()?
                .unwrap_or(10),
            time,
            // Default 120s per game: ~25x the slowest measured game
            // (v9 searched, ~0.7s), so it fires only on a genuine hang.
            // `ARENA_GAME_TIMEOUT` overrides it for a whole sweep.
            game_timeout: game_timeout.unwrap_or_else(|| {
                std::env::var("ARENA_GAME_TIMEOUT")
                    .ok()
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(120)
            }),
            // Lanes default to every core: the v8-vs-v7 evidence run is the
            // thing that takes minutes, and the parallel form is verified
            // byte-identical. A fixed --games N never needs more lanes than
            // games, which the runner enforces.
            jobs: jobs.unwrap_or_else(|| {
                std::env::var("ARENA_JOBS")
                    .ok()
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .filter(|&v| v > 0)
                    .unwrap_or_else(|| {
                        std::thread::available_parallelism()
                            .map(|n| n.get())
                            .unwrap_or(1)
                    })
            }),
            games,
            seed,
            deck: positional
                .get(3)
                .copied()
                .unwrap_or("5CP3Z idou")
                .to_string(),
            audit,
            snapshots,
            compare,
            outcomes,
            aivat,
            vs,
            deck2,
            trace,
            logs,
            check_p,
            fuzz_decks,
            env,
            batch,
            replay,
            mix,
        })
    }

}

/// The deal for game `N` under base seed `S`.
///
/// It must be a pure function of `(S, N)` — that is what makes two runs on one
/// seed pair game-for-game — and it must ALSO mix, so that changing `S` changes
/// every deal rather than shifting the whole sequence by one.
///
/// It used to be `S + N - 1`. That is pure, and it is also why "400 games x 3
/// seeds x both seats = 2400 games" was never 2400 games: seed 12 game 1 and
/// seed 11 game 2 are the SAME deal, so seeds 11, 12 and 13 over 400 games
/// cover roughly 402 distinct deals rather than 1200, and the two seats cover
/// roughly 402 again. Every confidence interval in this project that quoted
/// "sigma about 0.9pp at n=3000" was computed from an n of about 3000 *listed*
/// games and about 800 *distinct* ones — roughly 1.9pp — and a change measured
/// on three "independent" seeds was really measured on one seed three times.
///
/// The multiplier is a 64-bit mix of the game index, so consecutive games land
/// far apart in the seed space and the three seeds stop overlapping.
/// Outcome of replaying (or shrinking) one recorded action sequence.
enum ReplayOutcome {
    /// The conservation invariant broke after `at` applied actions.
    Break { at: usize, error: String },
    /// Every action applied and the invariant held to the end.
    Clean,
    /// The recorded action at `at` is no longer legal — upstream behaviour
    /// moved and the recipe is stale.
    Diverged { at: usize },
}

/// Apply `actions` to the deal identified by `(base_seed, game)`, checking
/// card conservation on both sides of every step, exactly like the arena.
fn replay_sequence(
    db: &mut Arc<CardDatabase>,
    base_seed: u32,
    game: u32,
    deck1: &[String],
    deck2: &[String],
    copy_id_base: Option<i16>,
    actions: &[Value],
) -> ArenaResult<ReplayOutcome> {
    let n1: Vec<String> = deck1.to_vec();
    let n2: Vec<String> = deck2.to_vec();
    // `db` must be the caller's OWN Arc: the deck builders register per-copy
    // card IDs via Arc::make_mut, and building on a temporary clone registers
    // them on a deep copy that is thrown away, leaving dangling IDs (the
    // deal's energy zone came up empty and the first play offer was wrong).
    //
    // Rebuild the recorded id space EXACTLY: the recipe's `copy_id_base` is
    // the id the game's first template copy was handed in the recording run,
    // so seeding the database to it makes `build_templates` hand out the same
    // ids to the same cards. The old code shifted ids by
    // `new_base - old_base`, which is a no-op whenever the replay database is
    // fresh (both bases equal the template count) even though the recorded
    // game's ids were far above it - that is why every recipe diverged at the
    // first action carrying a card id.
    if let Some(base) = copy_id_base {
        let db = Arc::make_mut(db);
        // Never truncate below the templates: ids below the template count
        // are the cards themselves, and a recipe base is always >= that.
        db.truncate_copies(base);
        if db.next_id < base {
            db.next_id = base;
        }
    }
    let (t1, t2) = build_templates(db, &n1, &n2);
    let (engine_seed, _arena_seed) = game_seeds(base_seed, game);
    rabuka_engine::rng::seed(engine_seed);
    let mut gs = deal_from_templates(db, &t1, &t2);
    let expected = gs.physical_card_multiset();
    for (k, recorded) in actions.iter().enumerate() {
        if let Err(error) = gs.check_card_conservation(&expected) {
            return Ok(ReplayOutcome::Break {
                at: k,
                error: format!("BEFORE-ACTION {k}: {error}"),
            });
        }
        // Restore the engine RNG to exactly where the recording run had it at
        // this decision, so mid-game refresh shuffles match the original.
        rabuka_engine::rng::restore(
            recorded
                .get("rng")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0),
        );
        let action_value = recorded.get("action").cloned().unwrap_or(Value::Null);
        let mut action: game_setup::Action = serde_json::from_value(action_value.clone())
            .map_err(|e| format!("recorded action {k} does not deserialize: {e}"))?;
        // `stage_area_index` is `#[serde(skip)]` on ActionParameters, so
        // deserialization silently drops the lane the recorder re-injected
        // into the JSON (audit_action). Without it `stage_area_from_parameters`
        // falls back to the `stage_area` string (null in headless recordings)
        // and the handler picks the first empty area — the wrong lane whenever
        // the recorded play was a baton touch onto a specific occupied lane.
        if let Some(index) = action_value
            .get("parameters")
            .and_then(|p| p.get("stage_area_index"))
            .and_then(Value::as_u64)
            .and_then(|v| u8::try_from(v).ok())
        {
            if let Some(params) = action.parameters.as_mut() {
                params.stage_area_index = Some(index);
            }
        }
        let legal = game_setup::generate_possible_actions(&gs);
        // Legality comparison: serialize the REMAPPED action (batch recipes
        // carry ids from a different DB), and drop `stage_area_index` because
        // fresh actions never serialize that serde-skip field.
        let mut match_value = serde_json::to_value(&action).unwrap_or(Value::Null);
        if let Some(obj) = match_value.get_mut("parameters").and_then(Value::as_object_mut) {
            obj.remove("stage_area_index");
        }
        let matches = legal
            .iter()
            .any(|a| serde_json::to_value(a).is_ok_and(|v| v == match_value));
        if !matches {
            return Ok(ReplayOutcome::Diverged { at: k });
        }
        if let Err(error) = game_setup::execute_action(&mut gs, &action) {
            return Ok(ReplayOutcome::Break {
                at: k,
                error: format!("action {k} ({}) failed: {error}", action.action_type),
            });
        }
        game_setup::settle_single_player_state(&mut gs);
        if let Err(error) = gs.check_card_conservation(&expected) {
            return Ok(ReplayOutcome::Break {
                at: k + 1,
                error,
            });
        }
    }
    Ok(ReplayOutcome::Clean)
}

/// Delta-debug a reproducing sequence: try removing each action in turn and
/// keep every removal whose shorter sequence STILL breaks conservation.
/// Sound because every trial re-applies the whole reduced prefix — a removed
/// no-op cannot be distinguished from a removed load-bearing step except by
/// re-running, and re-running is exactly what this does.
///
/// One pass, greedy: order is preserved (a reordered sequence is a different
/// game), so the result is a subsequence, not a rewrite.
fn shrink_sequence(
    db: &mut Arc<CardDatabase>,
    base_seed: u32,
    game: u32,
    deck1: &[String],
    deck2: &[String],
    copy_id_base: Option<i16>,
    actions: &[Value],
) -> ArenaResult<(Vec<Value>, ReplayOutcome)> {
    let mut current: Vec<Value> = actions.to_vec();
    let mut i = 0;
    while i < current.len() {
        let mut trial = current.clone();
        trial.remove(i);
        let outcome = replay_sequence(db, base_seed, game, deck1, deck2, copy_id_base, &trial)?;
        if matches!(outcome, ReplayOutcome::Break { .. }) {
            current = trial; // keep the shorter sequence, retry the same index
        } else {
            i += 1;
        }
    }
    let outcome = replay_sequence(db, base_seed, game, deck1, deck2, copy_id_base, &current)?;
    Ok((current, outcome))
}

fn replay_failure(path: &std::path::Path, db: &mut Arc<CardDatabase>) -> ArenaResult<()> {
    let doc: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let base_seed = doc["base_seed"].as_u64().as_u32_or_err("base_seed")?;
    let game = doc["game"].as_u64().as_u32_or_err("game")?;
    let deck1: Vec<String> = serde_json::from_value(doc["deck1"].clone())?;
    let deck2: Vec<String> = serde_json::from_value(doc["deck2"].clone())?;
    // Recipes written before `copy_id_base` existed have no remap; they were
    // recorded against a fresh DB, which is what replay builds anyway.
    let copy_id_base = doc["copy_id_base"]
        .as_i64()
        .and_then(|v| i16::try_from(v).ok());
    let actions: Vec<Value> = serde_json::from_value(doc["actions"].clone())?;
    eprintln!(
        "REPLAY game={game} base_seed={base_seed} actions={} decks {}/{} entries",
        actions.len(),
        deck1.len(),
        deck2.len()
    );
    match replay_sequence(db, base_seed, game, &deck1, &deck2, copy_id_base, &actions)? {
        ReplayOutcome::Break { at, error } => {
            eprintln!("REPLAY reproduced: conservation broke after {at} actions");
            eprintln!("REPLAY {error}");
            // Debugging an already-minimized recipe: re-minimizing replays the
            // game once per action, which multiplies a debug trace by the
            // sequence length. The failure is already reproduced at this point.
            if std::env::var_os("RABUKA_REPLAY_NO_MIN").is_some() {
                return Ok(());
            }
            eprintln!("REPLAY minimizing (one removal per trial, order preserved)…");
            let (shrunk, outcome) =
                shrink_sequence(db, base_seed, game, &deck1, &deck2, copy_id_base, &actions)?;
            let at = match outcome {
                ReplayOutcome::Break { at, error } => {
                    eprintln!("REPLAY minimized break after {at} actions: {error}");
                    at
                }
                _ => {
                    eprintln!("REPLAY minimized sequence did NOT reproduce — keeping the full one");
                    actions.len()
                }
            };
            eprintln!(
                "REPLAY {} -> {} actions ({:.0}% of the original sequence)",
                actions.len(),
                shrunk.len(),
                100.0 * shrunk.len() as f64 / actions.len().max(1) as f64
            );
            let mut out = doc.clone();
            out["actions"] = json!(shrunk);
            out["breaks_after"] = json!(at);
            let out_path = path.with_extension("min.json");
            std::fs::write(&out_path, serde_json::to_vec_pretty(&out)?)?;
            eprintln!("REPLAY minimized recipe written to {}", out_path.display());
            // A minimized repro that breaks is the deliverable; exit success so
            // callers can distinguish "reproduced" from "diverged" in scripts.
            Ok(())
        }
        ReplayOutcome::Clean => {
            eprintln!(
                "REPLAY all {} actions applied cleanly — the failure no longer reproduces \
                 (the engine moved since the recipe was written; the file is stale)",
                actions.len()
            );
            // Non-zero: a stale recipe is a failed replay, and scripts must be
            // able to tell it from a reproduced failure (exit 0, minimized
            // recipe written above).
            Err("replay did not reproduce the failure".into())
        }
        ReplayOutcome::Diverged { at } => {
            eprintln!(
                "REPLAY diverged at action {at}: the recorded action is no longer legal, \
                 so earlier behaviour changed and the rest of the recipe is unreachable"
            );
            Err(format!("replay diverged at action {at}").into())
        }
    }
}

trait U32Field {
    fn as_u32_or_err(&self, field: &str) -> ArenaResult<u32>;
}

impl U32Field for Option<u64> {
    fn as_u32_or_err(&self, field: &str) -> ArenaResult<u32> {
        self.and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| format!("failure file is missing a usable `{field}`").into())
    }
}

fn game_seeds(base: u32, game: u32) -> (u32, u64) {
    let mixed = splitmix64(
        (u64::from(base) << 32) ^ u64::from(game).wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let engine = (mixed % u64::from(u32::MAX)) as u32 + 1;
    (engine, 0x5EED_1234_ABCD_0001 ^ u64::from(engine))
}

/// SplitMix64 finalizer: a bijection on 64 bits with good avalanche. Used so
/// that `(--seed, N)` maps to well-separated seeds instead of a shifted run.
fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = z;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

// -- Paired A/B significance ------------------------------------------------
//
// The deal for game N is a pure function of (--seed, N), so two runs on the
// same seed face IDENTICAL shuffles. That makes the comparison paired, and a
// paired test is far more sensitive than two independent win-rate tallies:
// it throws away the between-game variance and only looks at the games where
// the two policies actually disagreed. Independent-tally noise is what made
// +/-2pp results unfalsifiable for this project (docs/BOT_STRATEGY.md 9.2
// shipped "+10" while discarding deltas of the same size).

/// One game's outcome, from P1's perspective. This is the unit of pairing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GameOutcome {
    engine_seed: u32,
    z1: u8,
    z2: u8,
    /// +1 P1 reached 3 first, -1 P2 did, 0 neither reached 3 (draw/stall).
    result: i8,
    turns: u8,
    /// Live phases each side actually took. The denominator of the guides'
    /// pace metric (section 1): placements per live phase.
    live_p1: u16,
    live_p2: u16,
    /// Sum of the P1 seat's chosen static action scores (0 unless `--aivat`).
    /// The control-variate baseline is measurable on the information set, so
    /// subtracting `c * dB` keeps the paired effect unbiased.
    baseline_p1: f64,
    /// The same for P2. The reported potential is the advantage
    /// `baseline_p1 - baseline_p2`, which is symmetric and correlates with the
    /// result far better than one seat alone.
    baseline_p2: f64,
}

impl GameOutcome {
    /// Placements per live phase for one side.
    ///
    /// The rule ceiling for a single side is 0.5, not 1.0: 8.4.7 moves exactly
    /// one card per won check, and a check has at most one winner unless the
    /// scores tie (8.4.6.2), which is the only way both seats score on the same
    /// check. `None` when the side never took a live phase, which would make the
    /// rate undefined rather than zero.
    #[allow(dead_code)]
    fn pace(&self, side: usize) -> Option<f64> {
        let (placed, phases) = if side == 0 {
            (self.z1 as f64, self.live_p1)
        } else {
            (self.z2 as f64, self.live_p2)
        };
        (phases > 0).then(|| placed / f64::from(phases))
    }
}

fn classify(z1: usize, z2: usize) -> i8 {
    if z1 >= 3 && z2 <= 2 {
        1
    } else if z2 >= 3 && z1 <= 2 {
        -1
    } else {
        0
    }
}

/// Log-factorials up to `n`, so the binomial tail can be summed in log space
/// without ever materialising a huge integer.
fn log_factorials(n: u64) -> Vec<f64> {
    let mut lf = Vec::with_capacity(n as usize + 1);
    lf.push(0.0);
    let mut acc = 0.0f64;
    for i in 1..=n {
        acc += (i as f64).ln();
        lf.push(acc);
    }
    lf
}

/// Exact two-sided McNemar p-value. Under H0 (the two policies are
/// interchangeable) the discordant pairs split Binomial(b + c, 1/2).
///
/// ## The bug this had, and why it mattered more than any bot change
///
/// It computed `C(n, k)` as `(lf[n] - lf[k] - lf[n-k]).exp()` and only divided
/// by `2^n` afterwards. `C(n, k)` for `k` near `n/2` grows like `2^n`, so the
/// exponential overflows `f64` (which tops out around `exp(709)`) once
/// `n * ln 2` exceeds it — roughly **`n > 1020` discordant pairs**. Past that
/// every term is `inf`, the tail is `inf`, and `(2.0 * inf).min(1.0)` is
/// **exactly 1.0**.
///
/// So the p-value was not wrong for large samples, it was *structurally unable
/// to be anything but 1.0*, and it reported that with no warning. Observed
/// directly: a run with 933 baseline-only and 1259 candidate-only discordant
/// pairs — about as lopsided as a paired test gets — printed
/// `exact McNemar two-sided p = 1.00000`. Any conclusion of the form "no
/// significant difference" drawn at n >= ~2000 from this function was a
/// statement about the arithmetic, not about the bots.
///
/// Fixed by staying in log space: the exponent carries `-n*ln2` so each term
/// is the probability itself, bounded by 1, and only the sum is formed.
fn mcnemar_exact_p(b: u64, c: u64) -> f64 {
    let n = b + c;
    if n == 0 {
        return 1.0;
    }
    let lf = log_factorials(n);
    let m = b.min(c);
    let ln2 = std::f64::consts::LN_2;
    let mut tail = 0.0f64;
    for k in 0..=m {
        let k = k as usize;
        // ln C(n,k) - n*ln2 == ln P(X = k) under Binomial(n, 1/2). Never
        // exponentiate the coefficient alone: that is the overflow.
        let log_term = lf[n as usize] - lf[k] - lf[n as usize - k] - (n as f64) * ln2;
        tail += log_term.exp();
    }
    (2.0 * tail).min(1.0)
}

/// Wilson score interval on a proportion, which behaves near 0 and 1 where the
/// normal approximation does not.
fn wilson_interval(successes: u64, trials: u64) -> (f64, f64) {
    if trials == 0 {
        return (0.0, 0.0);
    }
    let n = trials as f64;
    let p = successes as f64 / n;
    let z = 1.959_963_984_540_054_f64; // 95%
    let denom = 1.0 + z * z / n;
    let centre = p + z * z / (2.0 * n);
    let margin = z * ((p * (1.0 - p) / n) + z * z / (4.0 * n * n)).sqrt();
    ((centre - margin) / denom, (centre + margin) / denom)
}

fn write_outcomes(path: &PathBuf, rows: &[GameOutcome]) -> ArenaResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut out = String::from(
        "game,engine_seed,success_p1,success_p2,result,turns,live_p1,live_p2,baseline_p1,baseline_p2\n",
    );
    for (i, r) in rows.iter().enumerate() {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            i + 1,
            r.engine_seed,
            r.z1,
            r.z2,
            r.result,
            r.turns,
            r.live_p1,
            r.live_p2,
            r.baseline_p1,
            r.baseline_p2
        ));
    }
    std::fs::write(path, out)?;
    Ok(())
}

fn read_outcomes(path: &PathBuf) -> ArenaResult<Vec<GameOutcome>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read outcomes {}: {e}", path.display()))?;
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if n == 0 || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 6 {
            return Err(format!("malformed outcomes line {}: {line}", n + 1).into());
        }
        rows.push(GameOutcome {
            engine_seed: f[1].parse()?,
            z1: f[2].parse()?,
            z2: f[3].parse()?,
            result: f[4].parse()?,
            turns: f[5].parse()?,
            // Tolerate logs written before these columns existed, so a
            // baseline from an older run still pairs instead of erroring.
            live_p1: f.get(6).and_then(|v| v.parse().ok()).unwrap_or(0),
            live_p2: f.get(7).and_then(|v| v.parse().ok()).unwrap_or(0),
            baseline_p1: f.get(8).and_then(|v| v.parse().ok()).unwrap_or(0.0),
            baseline_p2: f.get(9).and_then(|v| v.parse().ok()).unwrap_or(0.0),
        });
    }
    Ok(rows)
}

/// Paired comparison of this run against a baseline, joined on engine seed.
/// Prints the discordant table, the exact test, and an interval on the
/// decisive-rate difference. This is the number a change should be judged on.
fn report_paired(baseline: &[GameOutcome], candidate: &[GameOutcome], base_label: &str) {
    // `--brief` is set by the caller when a run is one cell of a sweep: the
    // score histogram, draw-type breakdown, stage-cost curve and telemetry
    // banner are all still computed and still valid, but twenty configurations
    // read one after another is 400 lines of scroll for two numbers each. The
    // win/loss/pace/verdict block is the part that decides anything.
    let brief = std::env::var_os("ARENA_BRIEF").is_some();
    let by_seed: std::collections::HashMap<u32, &GameOutcome> =
        baseline.iter().map(|r| (r.engine_seed, r)).collect();
    let mut joined = 0u64;
    let mut seed_mismatch = 0u64;
    // Discordant: (baseline wins / candidate loses) and the reverse.
    let mut b_only = 0u64;
    let mut c_only = 0u64;
    let mut both_win = 0u64;
    let mut both_lose = 0u64;
    let mut both_draw = 0u64;
    let mut base_decisive = 0u64;
    let mut cand_decisive = 0u64;

    for c in candidate {
        let Some(b) = by_seed.get(&c.engine_seed) else {
            seed_mismatch += 1;
            continue;
        };
        joined += 1;
        if b.result != 0 {
            base_decisive += 1;
        }
        if c.result != 0 {
            cand_decisive += 1;
        }
        match (b.result, c.result) {
            (0, 0) => both_draw += 1,
            (x, y) if x == y => {
                if x > 0 {
                    both_win += 1;
                } else {
                    both_lose += 1;
                }
            }
            (x, y) => {
                // x is the baseline's sign, y the candidate's.
                let baseline_won = x > 0;
                let candidate_won = y > 0;
                if baseline_won && !candidate_won {
                    b_only += 1;
                } else if !baseline_won && candidate_won {
                    c_only += 1;
                } else {
                    // One side decided, the other drew.
                    if baseline_won {
                        b_only += 1;
                    } else {
                        c_only += 1;
                    }
                }
            }
        }
    }

    let p = mcnemar_exact_p(b_only, c_only);
    let (blo, bhi) = wilson_interval(base_decisive, joined);
    let (clo, chi) = wilson_interval(cand_decisive, joined);

    println!("PAIRED A/B (joined on engine seed = identical deal)");
    if !brief {
        println!("  baseline : {base_label}");
    }
    println!(
        "  joined games {joined} | unpaired (seed absent from baseline) {seed_mismatch}"
    );
    if !brief {
        println!("  concordant: both win {both_win} | both lose {both_lose} | both draw {both_draw}");
    }
    println!("  DISCORDANT: baseline-only {b_only} | candidate-only {c_only}");
    if !brief {
        println!(
            "  decisive rate  baseline {:.1}% [{:.1}, {:.1}]   candidate {:.1}% [{:.1}, {:.1}]",
            100.0 * base_decisive as f64 / joined.max(1) as f64,
            100.0 * blo,
            100.0 * bhi,
            100.0 * cand_decisive as f64 / joined.max(1) as f64,
            100.0 * clo,
            100.0 * chi
        );
    }
    let swing = 100.0
        * (cand_decisive as f64 - base_decisive as f64)
        / joined.max(1) as f64;
    if !brief {
        println!("  decisive-rate swing: {:+.2} pp", swing);
    }
    println!("  exact McNemar two-sided p = {p:.5}");

    // AIVAT-style control variate. The per-game baseline is the P1 seat's sum
    // of chosen static scores, which is measurable on the information set and
    // never on the hidden world, so `raw - c * dB` remains an unbiased estimate
    // of the paired effect for any `c`; the fitted `c` only removes variance.
    let mut cv_a: Vec<(f64, f64)> = Vec::new();
    let mut cv_b: Vec<(f64, f64)> = Vec::new();
    for c in candidate {
        let Some(b) = by_seed.get(&c.engine_seed) else {
            continue;
        };
        // Advantage potential, symmetric across seats.
        cv_a.push((
            f64::from(c.result),
            c.baseline_p1 - c.baseline_p2,
        ));
        cv_b.push((
            f64::from(b.result),
            b.baseline_p1 - b.baseline_p2,
        ));
    }
    let any_baseline = cv_a.iter().any(|p| p.1 != 0.0) || cv_b.iter().any(|p| p.1 != 0.0);
    if any_baseline {
        if let Some(e) = rabuka_engine::bot::reach::control_variate_effect(&cv_a, &cv_b) {
            let ratio = if e.raw_variance > 0.0 {
                e.adjusted_variance / e.raw_variance
            } else {
                1.0
            };
            println!(
                "  AIVAT-style CV: raw {:+.4} -> adjusted {:+.4}  (c={:.3}, rho={:.3}, variance {:.2}x)",
                e.raw_effect, e.adjusted_effect, e.coefficient, e.correlation, ratio
            );
        }
    } else if !brief {
        println!("  AIVAT-style CV: no baselines recorded (run both arms with --aivat)");
    }

    // The pace metric, paired. Win rate is a race outcome and hides why; the
    // guides' own instrument is placements per live phase (section 1), and it
    // moves several times more per game than the win/loss tally does.
    //
    // Reported for BOTH sides. It is only informative for a side whose policy
    // actually changed: in a v8-vs-v7 matchup the P2 delta is pinned near zero
    // by construction, because v7 played exactly the same games.
    for (side, label) in [(0usize, "P1"), (1usize, "P2")] {
        // (baseline place, baseline phases, candidate place, candidate phases)
        let mut pairs: Vec<(f64, f64, f64, f64)> = Vec::new();
        for c in candidate {
            let Some(b) = by_seed.get(&c.engine_seed) else {
                continue;
            };
            let pick = |g: &GameOutcome| -> (f64, f64) {
                if side == 0 {
                    (f64::from(g.z1), f64::from(g.live_p1))
                } else {
                    (f64::from(g.z2), f64::from(g.live_p2))
                }
            };
            let (bp, bq) = pick(b);
            let (cp, cq) = pick(c);
            if bq > 0.0 && cq > 0.0 {
                pairs.push((bp, bq, cp, cq));
            }
        }
        if pairs.len() < 2 {
            continue;
        }
        let pooled = |side_index: usize| -> f64 {
            let (place_at, phase_at) = if side_index == 0 { (0, 1) } else { (2, 3) };
            let place: f64 = pairs
                .iter()
                .map(|p| if place_at == 0 { p.0 } else { p.2 })
                .sum();
            let phase: f64 = pairs
                .iter()
                .map(|p| if phase_at == 1 { p.1 } else { p.3 })
                .sum();
            if phase <= 0.0 {
                0.0
            } else {
                place / phase
            }
        };
        let base_rate = pooled(0);
        let cand_rate = pooled(1);
        let observed = cand_rate - base_rate;

        // Paired bootstrap over games. Deterministic LCG so the interval is
        // reproducible: these numbers gate ship decisions, so an interval that
        // moved between runs would be worse than no interval at all.
        let n = pairs.len();
        let mut deltas: Vec<f64> = Vec::with_capacity(2000);
        let mut rng = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..2000 {
            let (mut bp, mut bq, mut cp, mut cq) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for _ in 0..n {
                rng ^= rng >> 12;
                rng ^= rng << 25;
                rng ^= rng >> 27;
                let p = pairs[(rng % n as u64) as usize];
                bp += p.0;
                bq += p.1;
                cp += p.2;
                cq += p.3;
            }
            deltas.push(
                (if cq > 0.0 { cp / cq } else { 0.0 }) - (if bq > 0.0 { bp / bq } else { 0.0 }),
            );
        }
        deltas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let (lo, hi) = (deltas[deltas.len() / 40], deltas[deltas.len() * 39 / 40]);
        let significant = lo > 0.0 || hi < 0.0;
        if brief {
            println!(
                "  pace ({label}) {base_rate:.4} -> {cand_rate:.4}  {observed:+.4} [{lo:+.4}, {hi:+.4}]{}",
                if significant { "  SIGNIFICANT" } else { "" }
            );
            continue;
        }
        println!(
            "  pace ({label}) baseline {base_rate:.4} -> candidate {cand_rate:.4}  delta {observed:+.4} [{lo:+.4}, {hi:+.4}]{}",
            if significant { "  SIGNIFICANT" } else { "" }
        );
    }

    // The verdict's SIGN has to come from the paired win count, not from the
    // decisive-rate swing.
    //
    // It used the swing, and the swing is the fraction of games that were
    // decisive. When both runs are fully decisive — no draws anywhere, which is
    // the normal case for a mirror matchup — the swing is exactly 0.0 for any
    // change at all, so the sign test fell through to the else branch and
    // printed "SIGNIFICANT REGRESSION" for a large win. Observed: a config that
    // took v8 from 44% to 53.9% (228 candidate-only wins against 105
    // baseline-only, p = 0.00000) was announced as a regression. Decisive rate
    // measures draw frequency, which is a property of the rules and the matchup,
    // not of whether the bot got better — it is a control, not a scoreboard.
    let base_wins = (both_win + b_only) as f64;
    let cand_wins = (both_win + c_only) as f64;
    let win_swing = if joined > 0 {
        100.0 * (cand_wins - base_wins) / joined as f64
    } else {
        0.0
    };
    println!(
        "  paired win rate {}: baseline {:.1}% -> candidate {:.1}%  ({:+.2} pp)",
        if brief { "P1" } else { "P1" },
        100.0 * base_wins / joined.max(1) as f64,
        100.0 * cand_wins / joined.max(1) as f64,
        win_swing,
    );
    println!(
        "  VERDICT: {}",
        if p < 0.05 {
            if win_swing > 0.0 {
                "SIGNIFICANT IMPROVEMENT"
            } else if win_swing < 0.0 {
                "SIGNIFICANT REGRESSION"
            } else {
                "SIGNIFICANT BUT NO WIN-RATE CHANGE (the p-value moved on a different set of games; treat as noise)"
            }
        } else {
            "no significant difference (do not ship a change on this evidence)"
        }
    );
}

/// One side's stage-cost curve: the running total and the sample count for
/// each turn. They are incremented together and consumed together, so they
/// travel as one value rather than as two parallel arrays.
struct StageCostCurve {
    total: [i32; CURVE_TURNS],
    samples: [u64; CURVE_TURNS],
}

impl StageCostCurve {
    fn new() -> Self {
        Self {
            total: [0i32; CURVE_TURNS],
            samples: [0u64; CURVE_TURNS],
        }
    }

    fn record(&mut self, turn: usize, cost: i32) {
        self.total[turn] += cost;
        self.samples[turn] += 1;
    }

    fn average(&self) -> Vec<String> {
        self.total
            .iter()
            .zip(self.samples.iter())
            .enumerate()
            .map(|(t, (sum, n))| {
                if *n == 0 {
                    format!("T{t}   -")
                } else {
                    format!("T{t} {:>2.1}", *sum as f64 / *n as f64)
                }
            })
            .collect()
    }
}

/// The guides' own definition of a healthy bot (docs/BOT_STRATEGY.md section 1),
/// reported next to the win rate so a change can be judged on the quantity the
/// doctrine actually cares about:
///
/// - ~1 placement per live phase per side from T2 on
/// - a rate of ~0.33 or below is "a defect, not an archetype"
/// - median game length T5-T8, hard band 5-9
fn report_health(
    rows: &[GameOutcome],
    live_p1: u64,
    live_p2: u64,
    curve_p1: &StageCostCurve,
    curve_p2: &StageCostCurve,
    end_cost: (i64, i64),
) {
    if rows.is_empty() {
        return;
    }
    let placed_p1: u64 = rows.iter().map(|r| u64::from(r.z1)).sum();
    let placed_p2: u64 = rows.iter().map(|r| u64::from(r.z2)).sum();
    let rate = |placed: u64, phases: u64| {
        if phases == 0 {
            0.0
        } else {
            placed as f64 / phases as f64
        }
    };
    let p1_rate = rate(placed_p1, live_p1);
    let p2_rate = rate(placed_p2, live_p2);

    let mut turns: Vec<u64> = rows.iter().map(|r| u64::from(r.turns)).collect();
    turns.sort_unstable();
    let q = |frac: f64| -> u64 {
        let idx = ((turns.len() as f64 - 1.0) * frac).round() as usize;
        turns[idx.min(turns.len() - 1)]
    };
    let (median, p90, max) = (q(0.5), q(0.9), *turns.last().unwrap_or(&0));

    // Pace ceilings, from 8.4.7 and 8.4.6.2.
    //
    // 8.4.7: "the player who won the live selects ONE card from their live card
    // zone and moves it to their success live card zone." A won check pays
    // exactly one placement, whatever the margin - so **one live phase can place
    // at most ONE card for a single side**.
    //
    // 8.4.6.2 pays two only in one case - equal total scores make BOTH players
    // winners - and 8.4.7.1 then withholds the move from any player already
    // holding 2+ successes. So:
    //
    //   per side, per phase : ceiling 1.0, reached by winning every phase
    //   combined, per phase: 1.0 typically, 2.0 on a tie below 2 successes
    //
    // The per-side ceiling is 1.0, NOT 0.5. Winning the game outright means
    // taking three checks in a row - 3 placements in 3 phases, a per-side pace
    // of 1.000 - which is why `pace_tenths_pace_allows_multiple_placements`
    // below asserts exactly that number. A previous version of this comment
    // divided the COMBINED ceiling of 1.0 by two seats and called the quotient a
    // per-side rule limit, then reported the run against it as "86% of the
    // physical maximum". That conflated an average of two players with a bound
    // on one: it declared a 1.0-per-side metric permanently unreachable and
    // concluded from the arithmetic that no live-set work could raise the win
    // rate. It could, and the ceiling never bound it in the first place.
    //
    // What the number still has to be read against is the win condition, not a
    // pace ceiling: 1.2.1.1 is first to THREE placements.
    let combined = p1_rate + p2_rate;
    println!("GUIDE HEALTH METRICS (docs/BOT_STRATEGY.md section 1)");
    println!(
        "  placements per live phase: P1 {:.3} | P2 {:.3} | combined {:.3}",
        p1_rate, p2_rate, combined
    );
    println!(
        "    ceiling is 1.000 per side (8.4.7 pays one card per won check) and ~1.000",
    );
    println!(
        "    combined, 2.000 on an 8.4.6.2 tie below 2 successes. This run is {:.0}% of the",
        100.0 * p1_rate
    );
    println!(
        "    per-side ceiling ({:.0}% / {:.0}%). The race is to 3 placements (1.2.1.1).",
        100.0 * p1_rate, 100.0 * p2_rate
    );
    println!(
        "  game length: median T{median} | p90 T{p90} | max T{max}   (target median T5-T8, hard band 5-9)"
    );
    if median > 9 {
        println!("    <-- median above the hard band: games are running long");
    } else if median < 5 {
        println!("    <-- median below the band: games may be ending before development matters");
    }

    // The development curve itself, averaged over games. Section 1 gives the
    // reference points (T1 about 4, T2 about 9, T3 about 13). A bot that wins
    // while trailing this curve is winning on the other seat's mistakes, which
    // is the trap that made v6 look like a 76% improvement.
    //
    // Bucket N is the board ENTERING turn N, which is the board turn N-1 built.
    // So the guide's T1=4 line is bucket T2, T2=9 is bucket T3, and so on.
    println!("  avg stage cost ENTERING each turn (guide board after Tn-1: T1~4, T2~9, T3~13)");
    println!("    P1 {}", curve_p1.average().join(" "));
    println!("    P2 {}", curve_p2.average().join(" "));
    let games = rows.len().max(1) as f64;
    println!(
        "  avg FINAL stage cost: P1 {:.1} | P2 {:.1}",
        end_cost.0 as f64 / games,
        end_cost.1 as f64 / games
    );
}

fn audit_card(db: &CardDatabase, id: i16) -> Value {
    if id < 0 {
        return Value::Null;
    }
    match db.get_card(id) {
        Some(card) => json!({
            "card_id": id,
            "card_no": card.card_no,
            "card_type": card.card_type,
            "base_cost": card.cost,
            "base_hearts": card.base_heart,
            "base_blades": card.blade,
            "blade_hearts": card.blade_heart,
            "required_hearts": card.need_heart,
            "base_score": card.score,
        }),
        None => json!({"card_id": id, "unresolved": true}),
    }
}

fn audit_cards(db: &CardDatabase, ids: &[i16]) -> Vec<Value> {
    ids.iter().map(|&id| audit_card(db, id)).collect()
}

/// Stage cards plus their LIVE state.
///
/// `audit_card` only carries printed values, so an audit view built from it
/// alone cannot tell an ability that waited a member from one that did
/// nothing, and cannot see a blade grant at all. That made several real
/// defects invisible in the decision stream and forced a full
/// `RUST_LOG=debug` rerun to adjudicate them:
///   * `PL!SP-bp5-009-AR` 鬼塚夏美 repeats its live-start procedure up to 4
///     more times. Every iteration looked like an identical decision because
///     neither the deck count nor the blade total was recorded.
///   * `PL!N-bp7-011-P` ミア・テイラー's −2 changes nothing in the printed
///     view, so a cost bug read as a no-op.
/// Orientation and the blade modifier are per-card, so they ride on the card
/// entry; the totals are per player.
fn audit_stage(gs: &GameState, ids: &[i16]) -> Vec<Value> {
    ids.iter()
        .map(|&id| {
            let mut card = audit_card(&gs.card_database, id);
            if id >= 0 && !card.is_null() {
                card["orientation"] =
                    json!(gs.mods.get_orientation_modifier(id).unwrap_or("active"));
                card["blade_mod"] = json!(gs.mods.get_blade_modifier(id));
            }
            card
        })
        .collect()
}

/// Per-player totals that the printed card list cannot express.
/// Every card a player owns, across all nine zones. NOT a conservation
/// invariant on its own: effects do move cards between players, and a
/// "look at the top N and pick one" resolution holds cards outside both
/// players' zones until it finishes. Recorded so a specific transfer can be
/// followed by hand, not so a scan can flag it as a leak.
fn zone_total(player: &rabuka_engine::player::Player) -> usize {
    player.hand.cards.len()
        + player.waitroom.cards.len()
        + player.main_deck.cards.len()
        + player.stage.stage.iter().filter(|&&c| c != -1).count()
        + player.live_card_zone.cards.len()
        + player.energy_zone.cards.len()
        + player.energy_deck.cards.len()
        + player.success_live_card_zone.cards.len()
        + player.exclusion_zone.cards.len()
}

fn audit_totals(gs: &GameState, seat: u8) -> Value {
    let player = gs.seat_player(seat);
    let db = &gs.card_database;
    json!({
        "seat": seat,
        "blade_total": rabuka_engine::bot::v8_model::active_blades(gs, seat, db),
        "stage_cost": rabuka_engine::bot::v8_model::stage_cost(gs, seat, db),
        "stage_count": player.stage.stage.iter().filter(|&&c| c != -1).count(),
        "zone_total": zone_total(player),
        "hand_count": player.hand.cards.len(),
        "waitroom_count": player.waitroom.cards.len(),
        "deck_count": player.main_deck.cards.len(),
        // Per-player zone census. Useful for following a suspected transfer,
        // but deliberately NOT asserted as 72: effects move cards between
        // players, and a "look at the top N, pick one" resolution parks cards
        // outside both players' zones until it finishes.
        "live_zone_count": player.live_card_zone.cards.len(),
        "energy_zone_count": player.energy_zone.cards.len(),
        "energy_deck_count": player.energy_deck.cards.len(),
        "success_zone_count": player.success_live_card_zone.cards.len(),
        "exclusion_count": player.exclusion_zone.cards.len(),
    })
}

fn decision_player(gs: &GameState) -> &rabuka_engine::player::Player {
    if gs.has_pending_choice() {
        if gs.can_player_act(0) {
            return &gs.player1;
        }
        if gs.can_player_act(1) {
            return &gs.player2;
        }
    }
    gs.active_player()
}

/// The question actually being asked, not just the options it produced.
///
/// `available_actions` shows that two options exist but not what they are for,
/// so a prompt repeated with an unchanged view was indistinguishable from a
/// loop: `PL!SP-bp5-009-AR` asks "Place top card of deck to waiting room?" and
/// then "Repeat effect?" through the SAME choice target
/// (`pay_optional_cost:skip_optional_cost`), and only the prompt text tells the
/// two apart. Bulk index lists are dropped so the record stays readable.
fn audit_pending_choice(gs: &GameState) -> Value {
    let Some(choice) = gs.get_pending_choice() else {
        return Value::Null;
    };
    let Ok(mut value) = serde_json::to_value(choice) else {
        return Value::Null;
    };
    if let Some(object) = value.as_object_mut() {
        object.remove("filtered_indices");
        object.remove("double_baton_pairs");
        object.remove("available_areas");
    }
    value
}

fn audit_view(gs: &GameState) -> Value {
    let own = decision_player(gs);
    let opponent = if own.id == gs.player1.id {
        &gs.player2
    } else {
        &gs.player1
    };
    let own_seat: u8 = if own.id == gs.player1.id { 0 } else { 1 };
    let opp_seat: u8 = 1 - own_seat;
    let db = &gs.card_database;
    json!({
        "own": {
            "player": own.id,
            "is_first_attacker": own.is_first_attacker,
            "hand": audit_cards(db, &own.hand.cards),
            "stage_left_center_right": audit_stage(gs, &own.stage.stage),
            "energy": {"active": own.energy_zone.active_count(), "total": own.energy_zone.cards.len()},
            "success_count": own.success_live_card_zone.cards.len(),
            "success": audit_cards(db, &own.success_live_card_zone.cards),
            "totals": audit_totals(gs, own_seat),
        },
        "opponent_public": {
            "stage_left_center_right": audit_stage(gs, &opponent.stage.stage),
            "success_count": opponent.success_live_card_zone.cards.len(),
            "success": audit_cards(db, &opponent.success_live_card_zone.cards),
            "totals": audit_totals(gs, opp_seat),
        },
    })
}

fn audit_action(gs: &GameState, action: &game_setup::Action) -> ArenaResult<Value> {
    use game_setup::ActionType;
    let mut value = serde_json::to_value(action)?;
    // `stage_area_index` is `#[serde(skip)]` on ActionParameters and `stage_area`
    // is only filled when display is enabled — which the headless arena turns off.
    // Without the lane index every play of a hand card is recorded as N identical
    // actions, so placement (and therefore which member a baton touch replaced)
    // was unverifiable from the audit. The index is public information, so it is
    // emitted even when the card itself is redacted below.
    if let Some(index) = action.parameters.as_ref().and_then(|p| p.stage_area_index) {
        value["parameters"]["stage_area_index"] = json!(index);
    }
    let references_card = matches!(
        action.action_type,
        ActionType::SelectMulligan
            | ActionType::SelectLiveCard
            | ActionType::PlayMemberToStage
            | ActionType::UseAbility
            | ActionType::SetLiveCard
            | ActionType::ChoiceSelect
    );
    if references_card {
        if let Some(id) = action.parameters.as_ref().and_then(|p| p.card_id) {
            let own = decision_player(gs);
            let opponent = if own.id == gs.player1.id {
                &gs.player2
            } else {
                &gs.player1
            };
            let visible = id >= 0
                && (own.hand.cards.contains(&id)
                    || own.stage.stage.contains(&id)
                    || own.success_live_card_zone.cards.contains(&id)
                    || own.waitroom.cards.contains(&id)
                    || opponent.stage.stage.contains(&id)
                    || opponent.success_live_card_zone.cards.contains(&id));
            if visible {
                value["resolved_card"] = audit_card(&gs.card_database, id);
            } else {
                value["identity_redacted"] = json!(true);
                value["description"] = Value::Null;
                value["description_ja"] = Value::Null;
                for field in [
                    "card_id",
                    "card_name",
                    "card_no",
                    "source_ability",
                    "base_cost",
                    "final_cost",
                    "available_areas",
                    "double_baton_pairs",
                ] {
                    value["parameters"][field] = Value::Null;
                }
            }
        }
    }
    Ok(value)
}

type ScoreFn = fn(&GameState, &[game_setup::Action], u8) -> Vec<(f64, String)>;

/// Exact-state equivalence oracle: identical legal-action offers and identical
/// v6/v7 numeric scoring behavior. Deliberately NOT a byte comparison —
/// independently rebuilt HashMaps serialize equal content in different
/// iteration orders while remaining logically identical.
fn behaviorally_equal(a: &GameState, b: &GameState) -> ArenaResult<bool> {
    let actions_a = game_setup::generate_possible_actions(a);
    let actions_b = game_setup::generate_possible_actions(b);
    for (tag, g) in [("a", a), ("b", b)] {
        let p1 = &g.player1;
        eprintln!(
            "[eq] {tag} p1 hand={:?} deck={:?} energy={:?}\n     p1 wr={:?} stage={:?}",
            p1.hand.cards,
            p1.main_deck.cards,
            p1.energy_zone.cards,
            p1.waitroom.cards,
            p1.stage.stage,
        );
        eprintln!(
            "[eq] {tag} p1 act={} p2 act={} p2 hand={:?} deck={:?} energy={:?} wr={:?} stage={:?}",
            p1.energy_zone.active_energy_count,
            g.player2.energy_zone.active_energy_count,
            g.player2.hand.cards,
            g.player2.main_deck.cards,
            g.player2.energy_zone.cards,
            g.player2.waitroom.cards,
            g.player2.stage.stage,
        );
        eprintln!(
            "[eq] {tag} hist={:?} trace={:?} mods={:?}",
            g.game_state_history, g.debug_trace, g.mods
        );
        if let Some(pass) = actions_a.first() {
            let mut sim = g.clone();
            let ok = game_setup::execute_action(&mut sim, pass).is_ok();
            game_setup::settle_single_player_state(&mut sim);
            eprintln!(
                "[eq] {tag} after Pass ok={ok} hand={:?} deck={:?} energy={:?} wr={:?} stage={:?}",
                sim.player1.hand.cards,
                sim.player1.main_deck.cards,
                sim.player1.energy_zone.cards,
                sim.player1.waitroom.cards,
                sim.player1.stage.stage,
            );
        }
    }
    if serde_json::to_value(&actions_a)? != serde_json::to_value(&actions_b)? {
        eprintln!(
            "[behaviorally_equal] legal actions differ\n  a({}) = {}\n  b({}) = {}",
            actions_a.len(),
            serde_json::to_value(&actions_a)?,
            actions_b.len(),
            serde_json::to_value(&actions_b)?
        );
        return Ok(false);
    }
    let me = if decision_player(a).id == a.player1.id {
        0u8
    } else {
        1u8
    };
    if decision_player(a).id != decision_player(b).id {
        eprintln!(
            "[behaviorally_equal] decision player differs: a={} b={}",
            decision_player(a).id,
            decision_player(b).id
        );
        return Ok(false);
    }
    for (i, score) in [
        strategy_v7::score_actions as ScoreFn,
        strategy_v8::score_actions_v8 as ScoreFn,
    ]
    .into_iter()
    .enumerate()
    {
        let x = policy_call(|| score(a, &actions_a, me));
        let y = policy_call(|| score(b, &actions_b, me));
        if x.len() != y.len() {
            eprintln!(
                "[behaviorally_equal] scorer {i} length differs: a={} b={}",
                x.len(),
                y.len()
            );
            return Ok(false);
        }
        for (j, ((s1, c1), (s2, c2))) in x.iter().zip(&y).enumerate() {
            if s1.to_bits() != s2.to_bits() || c1 != c2 {
                eprintln!(
                    "[behaviorally_equal] scorer {i} entry {j} differs: \
                     a=({:?}, {}) b=({:?}, {})\n  action={}",
                    s1,
                    c1,
                    s2,
                    c2,
                    serde_json::to_string(&actions_a[j])?
                );
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn corpus_fold(seed: u32) -> &'static str {
    if seed.is_multiple_of(5) {
        "holdout"
    } else {
        "train"
    }
}

fn snapshot_eligible(gs: &GameState) -> bool {
    gs.current_phase == Phase::Main
        && gs.game_result == GameResult::Ongoing
        && gs.get_pending_choice().is_none()
        && gs.ability_queue.is_idle()
        && gs.ability_queue.is_empty()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedCard {
    id: i16,
    card_no: String,
    identity: Value,
}

/// Opt-in full-hidden-state capture for offline exact-state debugging.
/// CONTAINS BOTH PLAYERS' PRIVATE INFORMATION (hands, deck order). Never a
/// fair counterfactual evaluation format; per-action scores are hindsight
/// diagnostics only.
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedPosition {
    format: String,
    schema: u32,
    metadata: Value,
    /// Global engine xorshift32 state captured pre-decision; restored before
    /// each bot's scoring/selection so scoring side effects (sim draws) don't
    /// shift subsequent engine RNG.
    engine_rng: u32,
    /// Arena LCG state (instance-owned, pub field) — resumed after replay.
    arena_rng: u64,
    /// Physical card copies with exact card_no identity; supports duplicate
    /// deck copies (per-copy IDs from create_copy).
    cards: Vec<SavedCard>,
    card_no_to_id: std::collections::BTreeMap<String, i16>,
    normalized_no_to_id: std::collections::BTreeMap<String, i16>,
    next_id: i16,
    /// Full GameState (serde fields; card_database skipped, reattached here).
    state: Vec<u8>,
    /// serde-skipped engine-internal fields (loop history, logs, scratch).
    internal_state: Vec<u8>,
    /// Offered actions at capture time; restore rejects any drift.
    offers: Value,
}

fn card_identity(card: &rabuka_engine::card::Card) -> ArenaResult<Value> {
    Ok(json!({
        "card": serde_json::to_value(card)?,
        "abilities": card.abilities.iter().map(|a| serde_json::to_value(a.resolve())).collect::<Result<Vec<_>, _>>()?,
    }))
}

impl SavedPosition {
    fn capture(gs: &GameState, arena_rng: &Lcg, metadata: Value) -> ArenaResult<Self> {
        if !snapshot_eligible(gs) {
            return Err("snapshot requires idle Main with no pending choices".into());
        }
        let db = &gs.card_database;
        let mut cards = db
            .iter_cards()
            .map(|(id, card)| {
                Ok(SavedCard {
                    id,
                    card_no: card.card_no.to_string(),
                    identity: card_identity(card)?,
                })
            })
            .collect::<ArenaResult<Vec<_>>>()?;
        cards.sort_by_key(|c| c.id);
        Ok(Self {
            format: "rabuka-arena-exact-state".into(),
            schema: 1,
            metadata,
            engine_rng: rabuka_engine::rng::checkpoint(),
            arena_rng: arena_rng.0,
            cards,
            card_no_to_id: db
                .card_no_to_id
                .iter()
                .map(|(k, &v)| (k.clone(), v))
                .collect(),
            normalized_no_to_id: db
                .normalized_no_to_id
                .iter()
                .map(|(k, &v)| (k.clone(), v))
                .collect(),
            next_id: db.next_id,
            state: rmp_serde::to_vec_named(gs)?,
            internal_state: rmp_serde::to_vec_named(&(
                &gs.game_state_history,
                &gs.structured_log,
                &gs.debug_trace,
                &gs.scratch_exp_blade,
                &gs.scratch_exp_score,
                &gs.scratch_exp_heart,
                &gs.scratch_entry_positions,
            ))?,
            offers: serde_json::to_value(game_setup::generate_possible_actions(gs))?,
        })
    }

    /// Rebuild the physical card database (unique per-copy IDs) and the full
    /// GameState, then verify card identity against the current card database
    /// and offers/v6/v7 scoring behavior against the captured record.
    fn restore(&self, templates: &CardDatabase) -> ArenaResult<GameState> {
        if self.format != "rabuka-arena-exact-state" || self.schema != 1 {
            return Err("unsupported snapshot format/schema".into());
        }
        let mut db = CardDatabase::new();
        for saved in &self.cards {
            let card = templates
                .card_no_to_id
                .get(&saved.card_no)
                .and_then(|&id| templates.get_card(id))
                .ok_or_else(|| format!("snapshot card unavailable: {}", saved.card_no))?;
            if card_identity(card)? != saved.identity {
                return Err(
                    format!("snapshot card/ability identity mismatch: {}", saved.card_no).into(),
                );
            }
            if saved.id < 0
                || saved.id >= self.next_id
                || db.insert_card(saved.id, card.clone()).is_some()
            {
                return Err("invalid or duplicate physical card ID".into());
            }
        }
        for (name, &id) in &self.card_no_to_id {
            if db.get_card(id).is_none_or(|c| c.card_no.as_ref() != name) {
                return Err("invalid exact card lookup in snapshot".into());
            }
        }
        for &id in self.normalized_no_to_id.values() {
            if db.get_card(id).is_none() {
                return Err("invalid normalized card lookup in snapshot".into());
            }
        }
        db.card_no_to_id = self
            .card_no_to_id
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        db.normalized_no_to_id = self
            .normalized_no_to_id
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        db.next_id = self.next_id;
        let mut gs: GameState = rmp_serde::from_slice(&self.state)?;
        gs.card_database = Arc::new(db);
        (
            gs.game_state_history,
            gs.structured_log,
            gs.debug_trace,
            gs.scratch_exp_blade,
            gs.scratch_exp_score,
            gs.scratch_exp_heart,
            gs.scratch_entry_positions,
        ) = rmp_serde::from_slice(&self.internal_state)?;
        if !snapshot_eligible(&gs) {
            return Err("snapshot state is not an idle Main position".into());
        }
        let offers = serde_json::to_value(game_setup::generate_possible_actions(&gs))?;
        if offers != self.offers {
            return Err("restored offers drift from captured offers".into());
        }
        Ok(gs)
    }

    /// Atomic-ish write: create-new temp file, fsync, rename; never overwrites.
    fn write(&self, path: &std::path::Path) -> ArenaResult<()> {
        if path.exists() {
            return Err(format!("refusing to overwrite snapshot {}", path.display()).into());
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| -> ArenaResult<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&rmp_serde::to_vec_named(self)?)?;
            file.sync_all()?;
            std::fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
}

/// Restores the global engine RNG state on drop, including panic paths.
struct RngRestore(u32);
impl Drop for RngRestore {
    fn drop(&mut self) {
        rabuka_engine::rng::restore(self.0);
    }
}

fn policy_call<T>(call: impl FnOnce() -> T) -> T {
    let restore = RngRestore(rabuka_engine::rng::checkpoint());
    let result = call();
    drop(restore);
    result
}

#[derive(Debug, PartialEq, Eq)]
enum PolicyRoute {
    Action,
    Mulligan,
    LiveSet,
}

fn policy_route(gs: &GameState) -> PolicyRoute {
    if gs.has_pending_choice() {
        return PolicyRoute::Action;
    }
    match gs.current_phase {
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => PolicyRoute::Mulligan,
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => PolicyRoute::LiveSet,
        _ => PolicyRoute::Action,
    }
}

fn choose_policy_action(
    gs: &GameState,
    actions: &[game_setup::Action],
    kinds: [BotKind; 2],
    neural: Option<&PolicyNet>,
    rng: &mut Lcg,
) -> game_setup::Action {
    let me = u8::from(decision_player(gs).id != gs.player1.id);
    let kind = kinds[me as usize];
    let setup_kind = if kind == BotKind::Neural {
        BotKind::V7
    } else {
        kind
    };
    // SETUP PHASES BELONG TO THE STRATEGY, NOT TO THE POLICY.
    //
    // The comment below argues the net should own mulligan and live-set. It is
    // measurably wrong: an untrained (or lightly trained) policy cannot
    // complete the live-set phase — it re-selects the same Live, the state hash
    // repeats, Rule 12-1 fires, and the game ends 0-0 at TURN 1. Measured in
    // this very binary: `neural v7 --games 40` scored 0-0 with 40 draws and
    // "avg turns/game 1.0" for both seats, on both a fresh and a trained
    // policy — every historical neural-vs-v7 gate number in this project is
    // that collapse, not a strength result.
    //
    // The collector has the same rule (see ppo_collect's `structural`), and
    // with it the net's games run 4-10 turns with real 3-2 results. The net
    // still owns every Main-phase decision, which is where the game is played.
    // `NEURAL_SETUP=1` restores the old behaviour for an ablation.
    let net_setup = std::env::var_os("NEURAL_SETUP").map_or(true, |v| v != "0");
    if kind == BotKind::Neural && !net_setup {
        match policy_route(gs) {
            PolicyRoute::Mulligan => {
                return policy_call(|| {
                    setup_kind.choose_mulligan(gs, actions, &gs.card_database)
                })
            }
            PolicyRoute::LiveSet => {
                return policy_call(|| {
                    setup_kind.choose_live_set(gs, actions, &gs.card_database)
                })
            }
            PolicyRoute::Action => {}
        }
    }
    // obs v2 / schema v8: the Neural bot owns EVERY routed phase - Main,
    // mulligan AND live set (previously mulligan/live-set fell through to the
    // v7 heuristics, so the net never made the card-economy decisions that
    // set up the rest of the game - the LOCM champion's defining move was the
    // end-to-end policy owning every phase). RPS gestures and the
    // attacker-order pick are intercepted before this function and stay
    // engine-controlled, matching the collector.
    if kind == BotKind::Neural {
        let Some(network) = neural else {
            return actions.first().cloned().unwrap_or(game_setup::Action {
                description: "pass".into(),
                description_ja: None,
                action_type: game_setup::ActionType::Pass,
                parameters: None,
                selected: None,
            });
        };
        // Diagnostic: route ONLY the live-card-set window to v7's purpose-built
        // public-info solver. Lets us measure how much of the neural bot's gap
        // is LiveCardSet without touching training or the exported policy.
        if std::env::var_os("NEURAL_LIVESET_V7").is_some_and(|v| v != "0") {
            if matches!(
                gs.current_phase,
                Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
            ) {
                return strategy_v7::choose_live_set_v7(gs, actions, &gs.card_database);
            }
        }
        if std::env::var_os("NEURAL_SEARCH").is_some_and(|v| v != "0") {
            let cfg = rabuka_engine::bot::neural_search::NeuralSearchConfig::from_env();
            return rabuka_engine::bot::neural_search::choose_action(network, gs, actions, me, &cfg);
        }
        let observation = PublicObservation::from_state(gs, me);
        let encoded = network.encode_state(&observation);
        let action_encodings: Vec<ActionEncoding> = actions
            .iter()
            .map(|action| ActionEncoding::from_action(action, &observation))
            .collect();
        let (logits, _) = network.evaluate_actions(&encoded, &action_encodings);
        let epsilon = std::env::var("NEURAL_EPSILON")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        let is_deselect = |a: &game_setup::Action| {
            matches!(
                a.action_type,
                game_setup::ActionType::SelectMulligan | game_setup::ActionType::SelectLiveCard
            ) && a.selected == Some(true)
        };
        let admissible: Vec<usize> = (0..actions.len())
            .filter(|&i| !is_deselect(&actions[i]))
            .collect();
        let candidates = if admissible.is_empty() {
            (0..actions.len()).collect::<Vec<_>>()
        } else {
            admissible
        };
        if epsilon > 0 && rng.range(10_000) < epsilon {
            return actions[candidates[rng.range(candidates.len())]].clone();
        }
        let index = candidates
            .iter()
            .copied()
            .max_by(|&left, &right| logits[left].total_cmp(&logits[right]))
            .unwrap_or(0);

        // `NEURAL_PASS_GUARD`: delegate the "stop developing" decision to the
        // teacher instead of asking a cloned policy to reproduce it.
        //
        // A behaviour-cloned net reached 53.2% holdout top-1 against a 16.7%
        // chance baseline on this corpus - it learned real structure - and then
        // played at 32.2% against its own teacher. The cause is measurable and
        // singular: the net passes on 4.2% of Main decisions where v7 passes on
        // 40.5%.
        //
        // That gap is structural, not a data deficit. v7 decides Pass by a
        // DELTA leaf (`v7_main::value`) - every weighted term coming out
        // non-positive - which is a relation over candidates, not a property of
        // the position. Cloning the argmax learns which ACTION wins and nothing
        // about the region where none of them do, so it never discovers the
        // stop state. Ten times more data did not move the accuracy, consistent
        // with a representation limit rather than a sample limit.
        //
        // So when enabled, Pass is scored by the teacher and the net only picks
        // among non-Pass actions. This is the standard DAgger-style split: clone
        // the discriminative decision, keep the generative "nothing helps" one.
        let pass_guard = std::env::var("NEURAL_PASS_GUARD")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some();
        if pass_guard {
            let pass_index = actions
                .iter()
                .position(|a| a.action_type == game_setup::ActionType::Pass);
            if let Some(pi) = pass_index {
                let teacher = policy_call(|| {
                    setup_kind.choose_action(gs, actions, me)
                });
                if teacher.action_type == game_setup::ActionType::Pass {
                    return teacher;
                }
                // Teacher chose to act. Restrict the net to the acting actions so
                // it can never answer "pass" by default.
                let mut best: Option<(usize, f32)> = None;
                for (i, act) in actions.iter().enumerate() {
                    if i == pi || act.action_type == game_setup::ActionType::Pass {
                        continue;
                    }
                    let score = logits[i];
                    if best.is_none_or(|(_, b)| score > b) {
                        best = Some((i, score));
                    }
                }
                if let Some((i, _)) = best {
                    return actions[i].clone();
                }
            }
        }
        return actions[index].clone();
    }
    match policy_route(gs) {
        PolicyRoute::Mulligan => {
            policy_call(|| setup_kind.choose_mulligan(gs, actions, &gs.card_database))
        }
        _ if kind == BotKind::Random => actions[rng.range(actions.len())].clone(),
        PolicyRoute::LiveSet => policy_call(|| {
            setup_kind.choose_live_set(gs, actions, &gs.card_database)
        }),
        PolicyRoute::Action => policy_call(|| kind.choose_action(gs, actions, me)),
    }
}

/// Replay one saved position offline: same RNG state restored before each
/// bot's scoring and selection; emits all available actions with card_no,
/// per-bot numeric scores (null if nonfinite), component breakdowns, chosen
/// indices. EXACT-STATE HINDSIGHT DIAGNOSTIC ONLY — not fair counterfactual
/// outcome evaluation; no win claims.
fn compare_position(saved: &SavedPosition, templates: &CardDatabase) -> ArenaResult<Value> {
    let _restore_rng = RngRestore(rabuka_engine::rng::checkpoint());
    let gs = saved.restore(templates)?;
    let actions = game_setup::generate_possible_actions(&gs);
    if actions.is_empty() {
        return Err("snapshot has no actions".into());
    }
    let me = gs.active_player_index();
    let mut bots = serde_json::Map::new();
    for (name, score, choose) in [
        (
            "v7",
            strategy_v7::score_actions as ScoreFn,
            strategy_v7::choose_action_v7
                as fn(&GameState, &[game_setup::Action], u8) -> game_setup::Action,
        ),
        (
            "v8",
        strategy_v8::score_actions_v8 as ScoreFn,

            strategy_v8::choose_action as fn(&GameState, &[game_setup::Action], u8) -> game_setup::Action,
        ),
    ] {
        rabuka_engine::rng::restore(saved.engine_rng);
        let scores = policy_call(|| score(&gs, &actions, me));
        if scores.len() != actions.len() {
            return Err("score/action length mismatch".into());
        }
        rabuka_engine::rng::restore(saved.engine_rng);
        let chosen = policy_call(|| choose(&gs, &actions, me));
        let chosen_value = serde_json::to_value(&chosen)?;
        let chosen_index = actions
            .iter()
            .position(|a| serde_json::to_value(a).ok().as_ref() == Some(&chosen_value))
            .ok_or("bot chose an action not offered")?;
        bots.insert(
            name.into(),
            json!({
                "chosen_index": chosen_index,
                "scores": scores.iter().map(|(score, components)| json!({
                    "score": if score.is_finite() { Some(*score) } else { None },
                    "components": components,
                })).collect::<Vec<_>>(),
            }),
        );
    }
    let available = actions
        .iter()
        .enumerate()
        .map(|(index, a)| {
            Ok(json!({
                "index": index,
                "card_no": a.parameters.as_ref().and_then(|p| p.card_id)
                    .and_then(|id| gs.card_database.get_card(id)).map(|c| c.card_no.as_ref()),
                "action": audit_action(&gs, a)?,
            }))
        })
        .collect::<ArenaResult<Vec<_>>>()?;
    Ok(json!({
        "format": "rabuka-arena-comparison", "schema": 1, "metadata": saved.metadata,
        "evaluation": "exact-state debugging only; hidden-state one-ply scores are not fair counterfactual outcome evaluation; no win claims",
        "snapshot_visibility": "full hidden state is stored offline only; view is policy player's hand and public opponent board",
        "score_semantics": "final native policy score after Pass override, not win probability; nonfinite values are null",
        "view": audit_view(&gs), "available_actions": available, "bots": bots,
        "engine_rng": saved.engine_rng, "arena_rng": saved.arena_rng.to_string(),
                        "policy_environment": std::env::vars().filter(|(key, _)| {
                            key.starts_with("V6_") || key.starts_with("V7_") || key.starts_with("V8_")
                        }).collect::<std::collections::BTreeMap<_, _>>(),
    }))
}

fn compare_path(path: &std::path::Path) -> ArenaResult<()> {
    let mut files = if path.is_dir() {
        std::fs::read_dir(path)?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "rmp"))
            .collect::<Vec<_>>()
    } else {
        vec![path.to_path_buf()]
    };
    files.sort();
    if files.is_empty() {
        return Err("no .rmp snapshots found".into());
    }
    let templates = fresh_database();
    let mut stdout = std::io::stdout().lock();
    for file in files {
        let saved: SavedPosition = rmp_serde::from_slice(&std::fs::read(&file)?)?;
        write_jsonl(&mut stdout, &compare_position(&saved, &templates)?)?;
    }
    Ok(())
}

#[derive(Default)]
struct DecisionAudit {
    game: u32,
    decision: u32,
    errors: u32,
    boundary: Option<(u8, Phase, String)>,
    boundary_id: u32,
    boundary_step: u32,
    seen: HashMap<String, u32>,
    /// Whether the run asked for an audit stream at all. `record` serializes
    /// the entire decision view per action, which is far too expensive to do
    /// for a run that will throw it away - so with no `--audit` the audit
    /// path is skipped exactly as it was when the stream was a live file.
    audit_on: bool,
    /// The physical card multiset at deal time. Checked after every action:
    /// a batch move that forgets its source, or a drain that pushes twice,
    /// must fail the game instead of quietly changing the deck's contents.
    conservation: Option<std::collections::BTreeMap<i16, usize>>,
    /// Every chosen action, in order, serialized. Written to the failure file
    /// when a conservation check aborts the game, so `--replay` can re-apply
    /// exactly this sequence and the first breaking step IS the minimized
    /// repro — no bot re-derivation, no re-derivation drift.
    history: Vec<Value>,
    /// Deal identity for the failure file: base seed, game index, and the two
    /// deck lists. `None` for callers that do not set it (batch runs).
    replay_meta: Option<Value>,
}

fn write_jsonl(writer: &mut impl Write, value: &Value) -> ArenaResult<()> {
    writer.write_all(&serde_json::to_vec(value)?)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn emit(audit: &mut Option<std::fs::File>, value: &Value) -> ArenaResult<()> {
    if let Some(writer) = audit {
        write_jsonl(writer, value)?;
    }
    Ok(())
}

impl DecisionAudit {
    fn record(
        &mut self,
        gs: &GameState,
        actions: &[game_setup::Action],
        chosen: &game_setup::Action,
    ) -> ArenaResult<Value> {
        let owner = decision_player(gs);
        let boundary = (
            gs.turn_number,
            gs.current_phase,
            owner.id.to_string(),
        );
        if self.boundary.as_ref() != Some(&boundary) {
            self.boundary = Some(boundary);
            self.boundary_id += 1;
            self.boundary_step = 0;
        }
        self.boundary_step += 1;
        let available = actions
            .iter()
            .map(|a| audit_action(gs, a))
            .collect::<ArenaResult<Vec<_>>>()?;
        let chosen_value = audit_action(gs, chosen)?;
        let snapshot = audit_view(gs);
        let selected = json!(gs.live_card_selected_indices);
        let signature = serde_json::to_string(&json!([
            gs.turn_number,
            gs.current_phase,
            owner.id,
            gs.active_player().id,
            snapshot,
            available,
            chosen_value,
            selected,
            gs.mulligan_selected_indices
        ]))?;
        let repeated_from = self.seen.insert(signature, self.decision);
        let selection_operation = match chosen.action_type {
            game_setup::ActionType::SelectLiveCard | game_setup::ActionType::SelectMulligan => {
                Some(if chosen.selected == Some(true) {
                    "deselect"
                } else {
                    "select"
                })
            }
            game_setup::ActionType::ConfirmLiveCardSet
            | game_setup::ActionType::ConfirmMulligan => Some("confirm"),
            _ => None,
        };
        Ok(json!({
            "event": "decision", "game": self.game, "decision": self.decision,
            "turn": gs.turn_number, "phase": gs.current_phase,
            "policy_player": owner.id,
            "active_player": gs.active_player().id,
            "pending_choice_player": gs.get_pending_choice_player_id(),
            "pending_choice": gs.get_pending_choice().is_some(),
            "pending_choice_detail": audit_pending_choice(gs),
            "boundary_id": self.boundary_id, "boundary_step": self.boundary_step,
            "repeated_visible_decision_from": repeated_from,
            "live_selected_hand_indices_before": selected,
            "mulligan_selected_hand_indices_before": gs.mulligan_selected_indices,
            "selection_operation": selection_operation,
            "debug_note": gs.debug_trace.last().cloned(),
            "v7_live_note": rabuka_engine::bot::strategy_v7::live_set_audit_note(gs),
            "view": snapshot, "chosen": chosen_value, "available_actions": available,
        }))
    }

    fn execute(
        &mut self,
        events: &mut Vec<Value>,
        gs: &mut GameState,
        actions: &[game_setup::Action],
        chosen: &game_setup::Action,
    ) -> ArenaResult<()> {
        self.decision += 1;
        // The engine RNG is global and is consumed by settles, triggers and bot
        // search between decisions, so the action list alone does NOT pin the
        // game: a mid-game refresh shuffles with whatever state the stream is
        // in. Recording the checkpoint at the top of each decision and
        // restoring it in `--replay` makes the recipe exact regardless.
        let rng_state = rabuka_engine::rng::checkpoint();
        // Events are buffered per game and written in game order by the merge
        // step. A parallel run finishes games out of order, and a JSONL audit
        // that interleaves two games is not a replay of either; the file this
        // produces is the same byte sequence the sequential run produced.
        if self.audit_on {
            events.push(self.record(gs, actions, chosen)?);
        }
        // Cleared per action so `cost_paid` describes THIS decision and nothing
        // else — a play only sets it after the cost is actually charged.
        gs.last_play_cost_paid = None;
        // Checked on BOTH sides of the action. Before the action it catches a
        // corruption introduced between decisions (a settle, a trigger, a
        // phase advance); after it names the action that caused one. Without
        // the pre-check a between-decision break would be blamed on whatever
        // action happened to run next.
        if let Some(expected) = &self.conservation {
            if let Err(error) = gs.check_card_conservation(expected) {
                let message = format!(
                    "ARENA game={} decision={} action={}: BEFORE-ACTION: {}",
                    self.game, self.decision, chosen.action_type, error
                );
                self.write_failure_file(&message);
                return Err(std::io::Error::new(std::io::ErrorKind::Other, message).into());
            }
        }
        // The lane travels in `stage_area_index`, which is `#[serde(skip)]` on
        // ActionParameters — a plain serialization drops it, and a replay then
        // resolves the play into the first empty area instead of the recorded
        // lane (wrong baton-touch replacement, "no member in target area").
        // Re-inject it exactly like audit_action does for the event stream.
        let mut chosen_value = serde_json::to_value(chosen).unwrap_or(Value::Null);
        if let Some(index) = chosen.parameters.as_ref().and_then(|p| p.stage_area_index) {
            chosen_value["parameters"]["stage_area_index"] = json!(index);
        }
        self.history.push(json!({
            "rng": rng_state,
            "action": chosen_value,
        }));
        let result = game_setup::execute_action(gs, chosen);
        if let Err(error) = &result {
            self.errors += 1;
            eprintln!(
                "ARENA game={} decision={} action={} failed: {}",
                self.game, self.decision, chosen.action_type, error
            );
        }
        if self.audit_on {
            events.push(json!({
                "event": "action_result", "game": self.game, "decision": self.decision,
                "execution_ok": result.is_ok(),
                // The price the engine ACTUALLY charged. The offer's `final_cost`
                // is only the price at offer time; a play that pauses for
                // 「プレイ時コスト軽減を使用しますか？」 is re-priced on resume, so
                // this is the only field that can tell a discount from a baton
                // replacement or an energy activation. `None` for non-play actions.
                "cost_paid": gs.last_play_cost_paid,
            }));
        }
        game_setup::settle_single_player_state(gs);
        if let Some(expected) = &self.conservation {
            if let Err(error) = gs.check_card_conservation(expected) {
                let message = format!(
                    "ARENA game={} decision={} action={}: {}",
                    self.game, self.decision, chosen.action_type, error
                );
                self.write_failure_file(&message);
                return Err(std::io::Error::new(std::io::ErrorKind::Other, message).into());
            }
        }
        Ok(())
    }

    /// Persist the exact replay recipe for this failure: base seed, game
    /// index, both deck lists, and every action taken up to and including the
    /// one that broke the invariant. `--replay <file>` re-applies the
    /// sequence step by step and stops at the FIRST breaking decision, which
    /// is the minimized repro — nothing after the break can matter.
    fn write_failure_file(&self, message: &str) {
        let Some(meta) = &self.replay_meta else {
            return;
        };
        let mut doc = meta.clone();
        doc["error"] = json!(message);
        doc["actions"] = json!(self.history);
        let path = std::path::PathBuf::from(format!("arena_failure_g{}.json", self.game));
        // This runs on the failure path itself: a write error must not mask
        // the conservation break that triggered it, so it reports and moves on.
        let payload = match serde_json::to_vec_pretty(&doc) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("ARENA could not serialize failure recipe: {e}");
                return;
            }
        };
        match std::fs::write(&path, payload) {
            Ok(()) => eprintln!(
                "ARENA failure recipe written to {} ({} actions) — replay with: \
                 cargo run --bin bot_arena -- --replay {}",
                path.display(),
                self.history.len(),
                path.display()
            ),
            Err(e) => eprintln!("ARENA could not write failure recipe: {e}"),
        }
    }
}

/// Bot identity lives in [`BotKind`] (`bot/registry.rs`): adding a version
/// means a new variant + dispatch lines there, never renames here.
use rabuka_engine::rng::Lcg;

fn build_templates(
    db: &mut Arc<CardDatabase>,
    n1: &[String],
    n2: &[String],
) -> (
    rabuka_engine::deck_builder::Deck,
    rabuka_engine::deck_builder::Deck,
) {
    game_setup::build_two_decks(db, n1, n2).expect("build decks")
}

/// One seeded random-draft deck pair for `--fuzz-decks`: both templates
/// plus the exact decklists they were built from (recorded in the
/// failure recipe so `--replay` rebuilds the same deal).
struct FuzzPair {
    t1: rabuka_engine::deck_builder::Deck,
    t2: rabuka_engine::deck_builder::Deck,
    nums1: Vec<String>,
    nums2: Vec<String>,
    /// `db.next_id` right before this pair's templates were built. The pair
    /// owns the 144 ids starting here (both seats, energy included), so a
    /// recipe recorded from this game can rebuild the exact same id space by
    /// seeding the replay database to this base. The chunk-wide base is not
    /// enough: game k of a chunk starts 144*k ids later.
    copy_base: i16,
}

/// The fuzz sampling pool: (base number, printed variants) per card type.
/// Base = card number without its final `-SUFFIX` segment, because
/// sibling rarity printings of one number are one card for deckbuilding
/// (≤4 copies) even though each carries its own card_no string.
fn fuzz_pool(db: &CardDatabase) -> (Vec<(String, Vec<String>)>, Vec<(String, Vec<String>)>) {
    use rabuka_engine::card::CardType;
    let mut members: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut lives: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (_, card) in db.iter_cards() {
        let map = match card.card_type {
            CardType::Member => &mut members,
            CardType::Live => &mut lives,
            CardType::Energy => continue,
        };
        let no: &str = card.card_no.as_ref();
        let base = no.rsplit_once('-').map(|(b, _)| b).unwrap_or(no).to_string();
        let variants = map.entry(base).or_default();
        if !variants.iter().any(|v| v == no) {
            variants.push(no.to_string());
        }
    }
    (members.into_iter().collect(), lives.into_iter().collect())
}

/// Sample `need` cards from one pool leg: shuffled bases, 1–4 copies
/// each (never past the 4-copy deckbuilding cap per base number), print
/// variant chosen per copy. Deterministic in (pool order, rng).
fn fuzz_sample(pool: &[(String, Vec<String>)], need: usize, rng: &mut Lcg) -> Vec<String> {
    let mut order: Vec<usize> = (0..pool.len()).collect();
    for i in (1..order.len()).rev() {
        let j = rng.range(i + 1);
        order.swap(i, j);
    }
    let mut out: Vec<String> = Vec::with_capacity(need);
    for &idx in &order {
        if out.len() >= need {
            break;
        }
        let variants = &pool[idx].1;
        let copies = (1 + rng.range(4)).min(need - out.len());
        for _ in 0..copies {
            out.push(variants[rng.range(variants.len())].clone());
        }
    }
    assert_eq!(out.len(), need, "fuzz pool exhausted before filling {need}");
    out
}

/// One seat's fuzz decklist for game `game`: 48 members + 12 lives
/// (energies come from `build_two_decks`' default-energy fill, the same
/// path every file decklist without energy lines takes).
fn fuzz_seat_decklist(
    members: &[(String, Vec<String>)],
    lives: &[(String, Vec<String>)],
    base_seed: u32,
    game: u32,
    seat: u32,
) -> Vec<String> {
    let mut rng = Lcg::new(
        (base_seed as u64)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ ((game as u64) << 32)
            ^ ((seat as u64).wrapping_mul(0x2545_F491_4F6C_DD1D).wrapping_add(1)),
    );
    let mut out = fuzz_sample(members, 48, &mut rng);
    out.extend(fuzz_sample(lives, 12, &mut rng));
    out
}

fn deal_from_templates(
    db: &Arc<CardDatabase>,
    t1: &rabuka_engine::deck_builder::Deck,
    t2: &rabuka_engine::deck_builder::Deck,
) -> GameState {
    let mut d1 = t1.clone();
    let mut d2 = t2.clone();
    d1.shuffle_main_deck();
    d1.shuffle_energy_deck();
    d2.shuffle_main_deck();
    d2.shuffle_energy_deck();
    let mut p1 = rabuka_engine::player::Player::new("p1".into(), "P1".into(), true);
    let mut p2 = rabuka_engine::player::Player::new("p2".into(), "P2".into(), false);
    p1.set_main_deck(d1.main_deck);
    p1.set_energy_deck(d1.energy_deck);
    p2.set_main_deck(d2.main_deck);
    p2.set_energy_deck(d2.energy_deck);
    let mut gs = GameState::new(p1, p2, Arc::clone(db));
    game_setup::setup_game(&mut gs);
    gs
}

fn my_hand_lives(gs: &GameState, is_p1: bool, db: &Arc<CardDatabase>) -> usize {
    let p = if is_p1 { &gs.player1 } else { &gs.player2 };
    p.hand
        .cards
        .iter()
        .filter(|&&c| {
            db.get_card(c)
                .is_some_and(|x| x.card_type == rabuka_engine::card::CardType::Live)
        })
        .count()
}

/// The two decklists the run will actually deal, seat 1 and seat 2.
///
/// This exists as one function because `--deck2` used to be a *report* rather
/// than an input: the second list was loaded, printed to stderr as
/// "ASYMMETRIC: seat1 and seat2 differ", and then dropped on the floor, with
/// seat 2 dealt the first list. Every asymmetric result recorded in this
/// project was therefore a mirror result wearing an asymmetric label - the
/// same way a hand-corrupting engine bug stayed invisible for its whole life,
/// because a mirror is the one configuration in which it cancels out.
///
/// A `--deck2` that resolves to the same list is a hard error rather than a
/// silent mirror, so a mislabelled run cannot be produced by a typo or by two
/// names that happen to resolve to the same cards.
fn seat_decklists(
    deck: &str,
    deck2: Option<&str>,
    load: &dyn Fn(&str) -> Vec<String>,
    missing: &dyn Fn(&str) -> ArenaResult<Vec<String>>,
) -> ArenaResult<(Vec<String>, Vec<String>)> {
    let one = load(deck);
    let Some(other) = deck2 else {
        return Ok((one.clone(), one));
    };
    let two = if other == deck {
        one.clone()
    } else {
        missing(other)?
    };
    if two == one {
        return Err(format!(
            "--deck2 {other} is the same decklist as --deck {deck}; the two seats cannot differ, \
             so this run would be a mislabelled mirror"
        )
        .into());
    }
    Ok((one, two))
}

/// Everything a game needs that never varies game to game. Borrowed by every
/// lane for the whole run; read-only, hence shareable.
struct Matchup<'a> {
    db: &'a Arc<CardDatabase>,
    t1: &'a rabuka_engine::deck_builder::Deck,
    t2: &'a rabuka_engine::deck_builder::Deck,
    p1_kind: BotKind,
    p2_kind: BotKind,
    /// `--mix`: weighted league members that replace the p2 seat per game.
    mix: Option<&'a [(BotKind, f64)]>,
    neural: Option<&'a PolicyNet>,
    base_seed: u32,
    game_timeout: u64,
    audit_on: bool,
    /// Record the P1 seat's per-decision score baseline for the control variate.
    aivat: bool,
    trace: bool,
    logs: bool,
    snapshots: Option<&'a std::path::Path>,
    deck_name: &'a str,
    /// The raw deck lists the templates were built from. Recorded in the
    /// failure file so `--replay` can rebuild the exact deal without knowing
    /// the deck names.
    deck_nums1: &'a [String],
    deck_nums2: &'a [String],
    /// First per-copy card id handed out for this matchup. In `--batch` the
    /// card DB is shared across jobs, so ids are NOT reproducible from a fresh
    /// DB; the recipe records this base and replay shifts every recorded
    /// `card_id` by `new_base - old_base`.
    copy_id_base: i16,
    /// `--fuzz-decks` per-game deck pairs; game N plays pair N-1
    /// (modulo length). `None` = the shared t1/t2 templates above.
    fuzz: Option<&'a [FuzzPair]>,
    /// Global index of game 1 of this matchup's chunk. Pair selection uses
    /// `game - fuzz_start - 1`; the game number itself stays global so seeds
    /// and failure recipes never depend on chunk boundaries.
    fuzz_start: u32,
}

/// One finished game as pure data - the unit lanes hand back and the merge
/// step folds into run totals. Nothing in it depends on which lane played it
/// or the order games finished; that is what makes a parallel run
/// byte-identical to the sequential one.
struct GameRecord {
    game: u32,
    z1: usize,
    z2: usize,
    turns: u8,
    live_p1: u64,
    live_p2: u64,
    end_reason: &'static str,
    game_result: GameResult,
    /// The old `total_actions`: Main-phase + pending-choice decisions only.
    actions: u64,
    end_cost_p1: i32,
    end_cost_p2: i32,
    /// (turn entering, cost p1, cost p2), sampled once per turn.
    curve: Vec<(usize, i32, i32)>,
    live_decisions: u32,
    live_folds: u32,
    main_phase_count: u64,
    empty_main_count: u64,
    outcome: GameOutcome,
    /// Audit-stream events in emission order (only when `--audit`).
    events: Vec<Value>,
    /// Trace rows for this game (only when `--trace`).
    trace: Vec<String>,
    /// Payload for `game_NNN.txt` (only when `--logs`). Written by the merge
    /// step, not here, because the header carries the running win totals.
    log: Option<GameLog>,
}

/// The `--logs` per-game file body minus the header, which needs the running
/// score only the merge step knows.
struct GameLog {
    result: String,
    z1: usize,
    z2: usize,
    rule_log: Vec<String>,
    structured: Vec<String>,
}

/// The run totals the report section consumes. Field names deliberately match
/// the locals the sequential loop used, so the reporting code is unchanged.
struct RunStats {
    games: u32,
    wins: [u32; 2],
    draws: u32,
    real_draws: u32,
    stall_draws: u32,
    stuck_ends: u32,
    timeout_ends: u32,
    final_hist: std::collections::BTreeMap<(u8, u8), u32>,
    total_actions: u64,
    total_turns: u64,
    live_decisions: u64,
    live_folds: u64,
    live_phases_p1: u64,
    live_phases_p2: u64,
    curve_p1: StageCostCurve,
    curve_p2: StageCostCurve,
    end_cost_p1: i64,
    end_cost_p2: i64,
    main_phase_count: u64,
    empty_main_count: u64,
    outcome_rows: Vec<GameOutcome>,
    trace_rows: Vec<String>,
    secs: f64,
}

impl RunStats {
    fn empty() -> Self {
        Self {
            games: 0,
            wins: [0, 0],
            draws: 0,
            real_draws: 0,
            stall_draws: 0,
            stuck_ends: 0,
            timeout_ends: 0,
            final_hist: std::collections::BTreeMap::new(),
            total_actions: 0,
            total_turns: 0,
            live_decisions: 0,
            live_folds: 0,
            live_phases_p1: 0,
            live_phases_p2: 0,
            curve_p1: StageCostCurve::new(),
            curve_p2: StageCostCurve::new(),
            end_cost_p1: 0,
            end_cost_p2: 0,
            main_phase_count: 0,
            empty_main_count: 0,
            outcome_rows: Vec::new(),
            trace_rows: Vec::new(),
            secs: 0.0,
        }
    }
}

impl std::ops::AddAssign for RunStats {
    /// Fold one fuzz chunk's totals into the run so the final report sees all
    /// games. Every counter is a pure sum, exactly like the per-lane fold.
    fn add_assign(&mut self, other: RunStats) {
        self.games += other.games;
        for i in 0..2 {
            self.wins[i] += other.wins[i];
        }
        self.draws += other.draws;
        self.real_draws += other.real_draws;
        self.stall_draws += other.stall_draws;
        self.stuck_ends += other.stuck_ends;
        self.timeout_ends += other.timeout_ends;
        for (key, count) in other.final_hist {
            *self.final_hist.entry(key).or_insert(0) += count;
        }
        self.total_actions += other.total_actions;
        self.total_turns += other.total_turns;
        self.live_decisions += other.live_decisions;
        self.live_folds += other.live_folds;
        self.live_phases_p1 += other.live_phases_p1;
        self.live_phases_p2 += other.live_phases_p2;
        for (dst, src) in [
            (&mut self.curve_p1, &other.curve_p1),
            (&mut self.curve_p2, &other.curve_p2),
        ] {
            for turn in 0..CURVE_TURNS {
                dst.total[turn] += src.total[turn];
                dst.samples[turn] += src.samples[turn];
            }
        }
        self.end_cost_p1 += other.end_cost_p1;
        self.end_cost_p2 += other.end_cost_p2;
        self.main_phase_count += other.main_phase_count;
        self.empty_main_count += other.empty_main_count;
        self.outcome_rows.extend(other.outcome_rows);
        self.trace_rows.extend(other.trace_rows);
        self.secs += other.secs;
    }
}

/// Play game `game` (1-based) under the matchup's base seed and return its
/// record.
///
/// All per-game mutable state lives here: the deal, the arena LCG, the
/// decision audit, every telemetry counter. The only process-wide state it
/// touches is the thread-local engine RNG - re-seeded from
/// `game_seeds(base_seed, game)` before anything else - plus the read-only
/// card database and content-addressed caches. That makes this function a
/// pure map from (seed, game) to record, which is what licenses running it
/// on any lane in any order.
fn play_game(game: u32, m: &Matchup) -> ArenaResult<GameRecord> {
    let db = m.db;
    // League mix: `--mix` replaces the p2 seat by a weighted member chosen
    // deterministically from the game index, so two runs on one seed still
    // pair game-for-game (same index -> same member).
    let p2_kind = m
        .mix
        .and_then(|mix| {
            rabuka_engine::bot::registry::weighted_kind_pick(mix, game, m.base_seed, false)
        })
        .unwrap_or(m.p2_kind);
    let p1_kind = m.p1_kind;
    let (engine_seed, arena_seed) = game_seeds(m.base_seed, game);
    rabuka_engine::rng::seed(engine_seed);
    let mut rng = Lcg(arena_seed);
    let mut decisions = DecisionAudit {
        game,
        audit_on: m.audit_on,
        ..Default::default()
    };
    let mut events: Vec<Value> = Vec::new();
    if m.audit_on {
        events.push(json!({
            "event": "game_start", "game": game,
            "engine_seed": engine_seed, "arena_seed": arena_seed.to_string(),
        }));
    }
    let (t1, t2, nums1, nums2, copy_id_base): (
        &rabuka_engine::deck_builder::Deck,
        &rabuka_engine::deck_builder::Deck,
        &[String],
        &[String],
        i16,
    ) = match m.fuzz {
        Some(pairs) => {
            let p = &pairs[((game - 1 - m.fuzz_start) as usize) % pairs.len()];
            (&p.t1, &p.t2, &p.nums1, &p.nums2, p.copy_base)
        }
        None => (m.t1, m.t2, m.deck_nums1, m.deck_nums2, m.copy_id_base),
    };
    let mut gs = deal_from_templates(db, t1, t2);
    decisions.conservation = Some(gs.physical_card_multiset());
    decisions.replay_meta = Some(json!({
        "base_seed": m.base_seed,
        "game": game,
        "deck1": nums1,
        "deck2": nums2,
        "copy_id_base": copy_id_base,
    }));
    let mut captured_turns = std::collections::HashSet::new();
    let mut end_reason = "iteration_cap";
    let mut last_turn = 0u8;
    // Per-GAME live phase counts. These must be per game, not the outer
    // run totals: recording the running total would make the paired pace
    // metric meaningless (a cumulative denominator against a per-game
    // numerator reads as ~0).
    let mut game_live_p1 = 0u64;
    let mut game_live_p2 = 0u64;
    let mut stuck = 0u32;
    let mut prev_phase = gs.current_phase;
    let mut timeline: Vec<String> = Vec::new();
    let mut cur_is_main = false;
    let mut cur_main_plays = 0u64;
    // Telemetry that used to accumulate in the outer scope.
    let mut action_ticks = 0u64;
    let mut live_decisions = 0u32;
    let mut live_folds = 0u32;
    let mut main_phase_count = 0u64;
    let mut empty_main_count = 0u64;
    let mut curve: Vec<(usize, i32, i32)> = Vec::new();
    let mut trace: Vec<String> = Vec::new();
    // AIVAT-style baselines: sums of each seat's chosen static scores
    // (--aivat only). The reported potential is their difference.
    let mut baseline_p1 = 0.0f64;
    let mut baseline_p2 = 0.0f64;
    // Reach filter (V16_REACH_EMIT). Sequential importance weights over K
    // determinized streams; see docs/POKER_BOT_RESEARCH.md (P2). The RNG is
    // checkpointed around every block so the game trajectory is unchanged.
    let reach_path = std::env::var("V16_REACH_EMIT").ok();
    let reach_particles: usize = std::env::var("V16_REACH_PARTICLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8)
        .clamp(2, 32);
    let reach_seat: u8 = std::env::var("V16_REACH_SEAT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let reach_temp: f64 = std::env::var("V16_REACH_TEMP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let reach_at: u64 = std::env::var("V16_REACH_AT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let mut reach_tracker: Option<rabuka_engine::bot::reach::ReachTracker> = None;
    let mut reach_decision = 0u64;
    let mut reach_emitted = false;
    // Offline world-set capture: record DAG decisions of the first game so an
    // RBWS set can be produced from THIS process's game afterwards. Nothing is
    // sampled or scored inline, so the trajectory cannot be perturbed.
    let reach_log_path = std::env::var("V16_REACH_LOG").ok();
    let mut reach_records: Vec<rabuka_engine::bot::reach::DecisionRecord> = Vec::new();
    let snap_row = |tag: &str, gs: &GameState| -> String {
        let lives_in_hand = |p: &rabuka_engine::player::Player| {
            p.hand
                .cards
                .iter()
                .filter(|&&c| {
                    db.get_card(c)
                        .is_some_and(|x| x.card_type == rabuka_engine::card::CardType::Live)
                })
                .count()
        };
        format!(
            "{},{},{},active={},live_p1={},live_p2={},succ_p1={},succ_p2={},hand_p1={} ({} lives),hand_p2={} ({} lives),en_p1={},en_p2={},cost_p1={},cost_p2={}",
            game,
            gs.turn_number,
            tag,
            if gs.active_player().id == "p1" { "P1" } else { "P2" },
            gs.player1.live_card_zone.cards.len(),
            gs.player2.live_card_zone.cards.len(),
            gs.player1.success_live_card_zone.cards.len(),
            gs.player2.success_live_card_zone.cards.len(),
            gs.player1.hand.cards.len(),
            lives_in_hand(&gs.player1),
            gs.player2.hand.cards.len(),
            lives_in_hand(&gs.player2),
            gs.player1.energy_zone.active_count(),
            gs.player2.energy_zone.active_count(),
            gs.player1
                .stage
                .stage
                .iter()
                .filter(|&&c| c >= 0)
                .map(|&c| db.get_card(c).and_then(|x| x.cost).unwrap_or(0) as u32)
                .sum::<u32>(),
            gs.player2
                .stage
                .stage
                .iter()
                .filter(|&&c| c >= 0)
                .map(|&c| db.get_card(c).and_then(|x| x.cost).unwrap_or(0) as u32)
                .sum::<u32>(),
        )
    };

    // Per-game wall clock. The 600-iteration cap bounds how many ACTIONS
    // a game can take; it says nothing about how long one action can
    // take, and a search with a bad budget against a wide action list
    // can spend minutes on a single decision while every counter looks
    // healthy. This deadline is what makes "the run cannot wedge"
    // true rather than approximately true.
    //
    // `ARENA_MAX_ACTIONS` raises the action cap for offline experiments with
    // very expensive policies: whole-turn PIMC as v8's Main produced 18/20
    // draws at the 600 default (games run out of actions, not turns), so a
    // strength measurement needs a bigger cap. Default 600 - shipped runs
    // are unchanged.
    let max_actions: usize = std::env::var("ARENA_MAX_ACTIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n: &usize| n > 0)
        .unwrap_or(600);
    let game_deadline = std::time::Duration::from_secs(m.game_timeout);
    let game_start = std::time::Instant::now();
    for _ in 0..max_actions {
        if game_start.elapsed() >= game_deadline {
            end_reason = "game_timeout";
            break;
        }
        if m.logs && gs.current_phase != prev_phase {
            trace.push(snap_row(&format!("ENTER:{:?}", gs.current_phase), &gs));
            prev_phase = gs.current_phase;
        }
        TurnEngine::check_victory_condition(&mut gs);
        if gs.game_result != GameResult::Ongoing {
            end_reason = "game_result";
            break;
        }
        if gs.turn_number == last_turn {
            stuck += 1;
            if stuck > 200 {
                end_reason = "same_turn_iteration_cap";
                break;
            }
        } else {
            stuck = 0;
            last_turn = gs.turn_number;
            // Guide development curve (section 1: T1=4, T2=9, T3=13). We
            // sample once per turn, at the first iteration of that turn,
            // so this is the board ENTERING turn N - which is the board
            // the previous turn built, i.e. the guide's T(N-1) line.
            // Summed (not maxed) across games so the report is a mean;
            // an earlier max/count pairing silently printed max/games and
            // read as a flat zero curve.
            let t = usize::from(gs.turn_number);
            if game == 1 && std::env::var("CURVE_DEBUG").is_ok() {
                eprintln!(
                    "CURVE turn={} phase={:?} cost_p1={} cost_p2={}",
                    gs.turn_number,
                    gs.current_phase,
                    stage_cost(&gs.player1, db),
                    stage_cost(&gs.player2, db),
                );
            }
            if t < CURVE_TURNS {
                curve.push((t, stage_cost(&gs.player1, db), stage_cost(&gs.player2, db)));
            }
            if m.logs {
                timeline.push(format!(
                    "TIMELINE t{} succ {}-{} hand {}({}L)/{}({}L) en {}/{}",
                    gs.turn_number,
                    gs.player1.success_live_card_zone.cards.len(),
                    gs.player2.success_live_card_zone.cards.len(),
                    gs.player1.hand.cards.len(),
                    my_hand_lives(&gs, true, db),
                    gs.player2.hand.cards.len(),
                    my_hand_lives(&gs, false, db),
                    gs.player1.energy_zone.active_count(),
                    gs.player2.energy_zone.active_count(),
                ));
            }
            if game == 1 && std::env::var("DUMP_STATE").is_ok() {
                for (lbl, p) in [("P1", &gs.player1), ("P2", &gs.player2)] {
                    eprintln!(
                        "T{} {} hand={} deck={} wr={} livezone={} succ={} en={}",
                        gs.turn_number,
                        lbl,
                        p.hand.cards.len(),
                        p.main_deck.cards.len(),
                        p.waitroom.cards.len(),
                        p.live_card_zone.cards.len(),
                        p.success_live_card_zone.cards.len(),
                        p.energy_zone.active_count(),
                    );
                }
                eprintln!("phase={:?}", gs.current_phase);
            }
        }

        if game_setup::auto_advance_one(&mut gs) {
            continue;
        }

        let actions = game_setup::generate_possible_actions(&gs);
        if actions.is_empty() {
            TurnEngine::advance_phase(&mut gs);
            continue;
        }

        let policy_is_p1 = decision_player(&gs).id == gs.player1.id;
        let me = if policy_is_p1 { 0u8 } else { 1u8 };
        // Opt-in capture: first eligible idle-Main decision per player
        // turn, hard-capped at 20 per game. RNG states captured as-is;
        // full hidden state is written offline only.
        if let Some(directory) = m.snapshots {
            if snapshot_eligible(&gs)
                && captured_turns.len() < 20
                && captured_turns.insert((gs.turn_number, me))
            {
                let metadata = json!({
                    "game": game, "game_seed": engine_seed, "base_seed": m.base_seed,
                    "decision": decisions.decision + 1, "turn": gs.turn_number,
                    "phase": gs.current_phase, "policy_player": decision_player(&gs).id,
                    "active_player": gs.active_player().id,
                    "fold": corpus_fold(engine_seed),
                    "split_rule": "game_seed modulo 5 == 0: holdout; otherwise train",
                    "sampling": "first eligible Main decision per player turn; at most 20 per game",
                    "deck": m.deck_name, "bots": [p1_kind.name(), p2_kind.name()],
        "policy_environment": std::env::vars().filter(|(key, _)| {
            key.starts_with("V6_") || key.starts_with("V7_") || key.starts_with("V8_")
        }).collect::<std::collections::BTreeMap<_, _>>(),
                });
                let saved = SavedPosition::capture(&gs, &rng, metadata)?;
                let restored = saved.restore(db)?;
                if !behaviorally_equal(&gs, &restored)? {
                    return Err("snapshot serialization is not lossless for this state".into());
                }
                saved.write(&directory.join(format!(
                    "{}-seed-{engine_seed:010}-decision-{:04}.rmp",
                    corpus_fold(engine_seed),
                    decisions.decision + 1,
                )))?;
            }
        }

        if gs.has_pending_choice() {
            let action = choose_policy_action(
                &gs,
                &actions,
                [p1_kind, p2_kind],
                m.neural,
                &mut rng,
            );
            decisions.execute(&mut events, &mut gs, &actions, &action)?;
            action_ticks += 1;
            continue;
        }

        // RPS: random for both (no information to decide with).
        if gs.current_phase == Phase::RockPaperScissors {
            let a = &actions[rng.range(actions.len())];
            decisions.execute(&mut events, &mut gs, &actions, a)?;
            continue;
        }

        // S6: when this side won RPS, take second attacker.
        //
        // `ARENA_ATTACKER_ORDER` exists because "which side should attack
        // first" is otherwise untestable in this harness. The default keeps
        // the historical S6 behaviour (RPS winner takes second) for BOTH
        // seats, which is symmetric but NOT random: order is then a
        // deterministic function of an RPS draw that both bots make blind,
        // so any first/second asymmetry is entangled with the draw.
        //
        //   `first`  - both sides always take first (isolates the other
        //               rules; the second slot is then unreachable)
        //   `second` - both sides always take second
        //   `flip`   - RPS winner takes FIRST (the S6 rule inverted)
        //   `random` - uniform over both actions, ignoring RPS
        //
        // A measured asymmetry under the default is therefore not evidence
        // about the order's value until re-run under `random`.
        if gs.current_phase == Phase::ChooseFirstAttacker {
            // Fixed 2026-11-25: `decision_player(&gs)` always returned `player1`
            // during `ChooseFirstAttacker`, so `won_rps` was false whenever P2
            // won RPS (giving P1 Second Attacker 75% of games and P2 only 25%).
            // Now the actual RPS winner (`gs.rps_winner`) chooses via the bot
            // registry (`choose_first_attacker`), making P1 and P2 symmetric
            // (50/50). Set `ARENA_ATTACKER_ORDER=legacy` to reproduce the old
            // 75/25 behaviour, or `first`/`second`/`random`/`flip`.
            let mode = std::env::var("ARENA_ATTACKER_ORDER").unwrap_or_default();
            let pick = |want_second: bool| {
                let target = if want_second {
                    rabuka_engine::game_setup::ActionType::ChooseSecondAttacker
                } else {
                    rabuka_engine::game_setup::ActionType::ChooseFirstAttacker
                };
                actions
                    .iter()
                    .find(|a| a.action_type == target)
                    .unwrap_or(&actions[0])
                    .clone()
            };
            let rps_winner_idx = if gs.rps_winner == Some(2) { 1 } else { 0 };
            let a = match mode.as_str() {
                "first" => pick(false),
                "second" => pick(true),
                "random" => actions[rng.range(actions.len())].clone(),
                "flip" => pick(false),
                "legacy" => {
                    let won_rps = gs.rps_winner == Some(if policy_is_p1 { 1 } else { 2 });
                    if won_rps {
                        pick(true)
                    } else {
                        actions[rng.range(actions.len())].clone()
                    }
                }
                _ => {
                    let winner_kind = [p1_kind, p2_kind][rps_winner_idx];
                    if winner_kind == BotKind::Random {
                        actions[rng.range(actions.len())].clone()
                    } else {
                        winner_kind.choose_first_attacker(&gs, &actions)
                    }
                }
            };
            decisions.execute(&mut events, &mut gs, &actions, &a)?;
            continue;
        }

        // Mulligan: dispatched through the registry (v1/random keep the hand).
        if matches!(
            gs.current_phase,
            Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
        ) {
            let a = choose_policy_action(
                &gs,
                &actions,
                [p1_kind, p2_kind],
                m.neural,
                &mut rng,
            );
            decisions.execute(&mut events, &mut gs, &actions, &a)?;
            continue;
        }

        // Live card set: dispatched through the registry (random rolls here
        // because the choice is a raw toggle index, not a policy).
        if matches!(
            gs.current_phase,
            Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
        ) {
            let a = choose_policy_action(
                &gs,
                &actions,
                [p1_kind, p2_kind],
                m.neural,
                &mut rng,
            );
            if a.action_type == rabuka_engine::game_setup::ActionType::ConfirmLiveCardSet {
                live_decisions += 1;
                if policy_is_p1 {
                    game_live_p1 += 1;
                } else {
                    game_live_p2 += 1;
                }
                if gs.live_card_selected_indices.is_empty() {
                    live_folds += 1;
                }
            }
            if m.trace {
                let card_no = a
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_id)
                    .and_then(|cid| db.get_card(cid))
                    .map(|c| c.card_no.to_string())
                    .unwrap_or_default();
                let sel: Vec<String> = gs
                    .live_card_selected_indices
                    .iter()
                    .map(|i| i.to_string())
                    .collect();
                trace.push(format!(
                    "{},{},{:?},{},CHOICE:{},{},sel=[{}],hand_lives={},live_p1={},live_p2={},succ_p1={},succ_p2={}",
                    game,
                    gs.turn_number,
                    gs.current_phase,
                    if policy_is_p1 { "P1" } else { "P2" },
                    a.action_type,
                    card_no,
                    sel.join("+"),
                    my_hand_lives(&gs, policy_is_p1, db),
                    gs.player1.live_card_zone.cards.len(),
                    gs.player2.live_card_zone.cards.len(),
                    gs.player1.success_live_card_zone.cards.len(),
                    gs.player2.success_live_card_zone.cards.len(),
                ));
            }
            decisions.execute(&mut events, &mut gs, &actions, &a)?;
            continue;
        }

        // Main phase.
        if m.trace && policy_is_p1 {
            for (ai, aa) in actions.iter().enumerate() {
                let cn = aa
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_id)
                    .and_then(|cid| db.get_card(cid))
                    .map(|c| c.card_no.to_string())
                    .unwrap_or_default();
                trace.push(format!(
                    "{},{},{:?},P1,OPT{},{},{},,,,,",
                    game, gs.turn_number, gs.current_phase, ai, aa.action_type, cn
                ));
            }
        }
        // Reach filter, part 1: emit the weighted world set BEFORE this
        // decision is taken, so the weights only use past actions.
        let mut reach_ctx: Option<(
            rabuka_engine::bot::observation::PublicObservation,
            Vec<String>,
        )> = None;
        if let Some(path) = reach_path.as_deref() {
            // Only decisions the Main DAG actually prices: a choice prompt is
            // routed elsewhere, so a world emitted there could never match.
            // BOTH seats update the filter: the reach likelihood that carries
            // information is the OPPONENT's action likelihood (their hand is
            // what the worlds disagree on). Worlds stay anchored on the target
            // seat's known hand, and only the target seat's decisions emit.
            if reach_log_path.is_none()
                && gs.current_phase == Phase::Main
                && !rabuka_engine::bot::solver::choice_eval::is_choice_prompt(&gs, &actions)
            {
                let saved = rabuka_engine::rng::checkpoint();
                let obs = rabuka_engine::bot::observation::PublicObservation::from_state(
                    &gs, reach_seat,
                );
                let own = rabuka_engine::bot::reach::information_set_card_numbers(&obs, db);
                let tracker = reach_tracker.get_or_insert_with(|| {
                    rabuka_engine::bot::reach::ReachTracker::new(
                        reach_particles,
                        u64::from(engine_seed),
                    )
                });
                if !reach_emitted && me == reach_seat && reach_decision >= reach_at {
                    let weights = tracker.weights();
                    let sampler =
                        rabuka_engine::bot::DeterminizationSampler::new_fair(db.clone(), &own);
                    let worlds: Vec<rabuka_engine::bot::reach::WeightedWorld> = tracker
                        .stream_seeds()
                        .iter()
                        .zip(&weights)
                        .map(|(&stream, &weight)| {
                            rabuka_engine::rng::seed((stream as u32) | 1);
                            let mut world = sampler.sample(&obs);
                            // The sampler's hand fill drops duplicate ids (its
                            // add_card probe rejects a second copy); the seat
                            // knows its own hand exactly, so restore it.
                            let player = if me == 0 {
                                &mut world.player1
                            } else {
                                &mut world.player2
                            };
                            player.hand.cards = obs.me.hand.iter().copied().collect();
                            rabuka_engine::bot::reach::WeightedWorld {
                                state: world,
                                weight,
                            }
                        })
                        .collect();
                    let _ = rabuka_engine::bot::reach::write_world_set(
                        std::path::Path::new(path),
                        &worlds,
                    );
                    reach_emitted = true;
                    eprintln!(
                        "V16_REACH_EMIT wrote {} worlds at decision {} (ESS {:.2})",
                        worlds.len(),
                        reach_decision,
                        tracker.ess()
                    );
                }
                rabuka_engine::rng::restore(saved);
                reach_ctx = Some((obs, own));
            }
        }
        // Main phase (and everything else policy-driven): registry dispatch.
        let action = choose_policy_action(
            &gs,
            &actions,
            [p1_kind, p2_kind],
            m.neural,
            &mut rng,
        );
        // Reach filter, part 2: fold this decision's likelihood into the tracker.
        if let Some((obs, own)) = reach_ctx {
            let saved = rabuka_engine::rng::checkpoint();
            let chosen = actions
                .iter()
                .position(|a| serde_json::to_value(a).ok() == serde_json::to_value(&action).ok())
                .unwrap_or(0);
            let tracker = reach_tracker.as_mut().expect("tracker exists with ctx");
            let sampler = rabuka_engine::bot::DeterminizationSampler::new_fair(db.clone(), &own);
            let mut ll = vec![0.0f64; reach_particles];
            for slot in 0..reach_particles {
                let stream = tracker.stream_seeds()[slot];
                rabuka_engine::rng::seed(
                    (stream ^ reach_decision.wrapping_mul(0x9E37_79B9_7F4A_7C15)) as u32 | 1,
                );
                let mut world = sampler.sample(&obs);
                // Worlds are anchored on the TARGET seat's known hand, whoever
                // is acting; the actor's hand stays as sampled so the
                // likelihood can actually separate worlds.
                let player = if reach_seat == 0 {
                    &mut world.player1
                } else {
                    &mut world.player2
                };
                player.hand.cards = obs.me.hand.iter().copied().collect();
                if let Some(scores) = rabuka_engine::bot::reach::world_action_scores(
                    &world,
                    &actions,
                    me,
                    rabuka_engine::bot::reach::PolicyModel::V8Static,
                    db,
                ) {
                    let p = rabuka_engine::bot::reach::softmax_likelihood(
                        &scores, chosen, reach_temp,
                    );
                    ll[slot] = p.max(1e-12).ln();
                }
            }
            let ess = tracker.update(&ll);
            if reach_path.is_some() {
                eprintln!(
                    "V16_REACH_UPDATE decision {} actor {} pre-resample ESS {:.2}/{} resamples {}",
                    reach_decision,
                    me,
                    ess,
                    reach_particles,
                    tracker.resamples()
                );
            }
            reach_decision += 1;
            rabuka_engine::rng::restore(saved);
        }
        if reach_log_path.is_some()
            && game == 1
            && me == reach_seat
            && gs.current_phase == Phase::Main
            && !rabuka_engine::bot::solver::choice_eval::is_choice_prompt(&gs, &actions)
        {
            let chosen = actions
                .iter()
                .position(|a| serde_json::to_value(a).ok() == serde_json::to_value(&action).ok())
                .unwrap_or(0);
            reach_records.push(rabuka_engine::bot::reach::DecisionRecord {
                seat: me,
                observation: rabuka_engine::bot::observation::PublicObservation::from_state(
                    &gs, me,
                ),
                actions: actions.clone(),
                scores: Vec::new(),
                chosen,
            });
        }
        // --aivat: record the chosen action's static score for the P1 seat.
        // `policy_call` restores the engine RNG around scoring, so the game
        // trajectory is identical to a run without the flag.
        if m.aivat && gs.current_phase == Phase::Main {
            let scores = policy_call(|| {
                rabuka_engine::bot::strategy_v8::score_actions_v8(&gs, &actions, me)
            });
            let chosen_value = serde_json::to_value(&action).ok();
            if let Some(idx) = actions
                .iter()
                .position(|a| serde_json::to_value(a).ok() == chosen_value)
            {
                if let Some((score, _)) = scores.get(idx) {
                    if score.is_finite() {
                        if me == 0 {
                            baseline_p1 += score;
                        } else {
                            baseline_p2 += score;
                        }
                    }
                }
            }
        }
        if gs.current_phase == Phase::Main {
            if !cur_is_main {
                cur_is_main = true;
                cur_main_plays = 0;
            }
            let is_pass = action.action_type == rabuka_engine::game_setup::ActionType::Pass;
            let is_deploy = action.action_type
                == rabuka_engine::game_setup::ActionType::PlayMemberToStage
                || (action.action_type == rabuka_engine::game_setup::ActionType::UseAbility
                    && action.parameters.as_ref().and_then(|p| p.use_baton_touch)
                        == Some(true));
            if is_deploy {
                cur_main_plays += 1;
            }
            if is_pass {
                main_phase_count += 1;
                if cur_main_plays == 0 {
                    empty_main_count += 1;
                }
                cur_is_main = false;
            }
        } else {
            cur_is_main = false;
        }
        if m.trace {
            let card_no = action
                .parameters
                .as_ref()
                .and_then(|p| p.card_id)
                .and_then(|cid| db.get_card(cid))
                .map(|c| c.card_no.to_string())
                .unwrap_or_default();
            trace.push(format!(
                "{},{},{:?},{},{},{},{},{},{},{}",
                game,
                gs.turn_number,
                gs.current_phase,
                if policy_is_p1 { "P1" } else { "P2" },
                action.action_type,
                card_no,
                gs.player1.live_card_zone.cards.len(),
                gs.player2.live_card_zone.cards.len(),
                gs.player1.success_live_card_zone.cards.len(),
                gs.player2.success_live_card_zone.cards.len(),
            ));
        }
        decisions.execute(&mut events, &mut gs, &actions, &action)?;
        action_ticks += 1;
    }
    let z1 = gs.player1.success_live_card_zone.cards.len();
    let z2 = gs.player2.success_live_card_zone.cards.len();
    if gs.game_result != GameResult::Ongoing {
        end_reason = "game_result";
    }
    if m.audit_on {
        events.push(json!({
            "event": "game_end", "game": game, "turn": gs.turn_number,
            "end_reason": end_reason, "game_result": gs.game_result,
            "success_counts": [z1, z2], "decisions": decisions.decision,
            "execution_errors": decisions.errors,
        }));
    }

    if let Some(path) = &reach_log_path {
        if game == 1 {
            let _ = rabuka_engine::bot::reach::write_decision_log(
                std::path::Path::new(path),
                &reach_records,
            );
            eprintln!("V16_REACH_LOG wrote {} decisions to {path}", reach_records.len());
        }
    }

    let outcome = GameOutcome {
        engine_seed,
        z1: z1.min(255) as u8,
        z2: z2.min(255) as u8,
        result: classify(z1, z2),
        turns: gs.turn_number,
        live_p1: game_live_p1.min(u16::MAX as u64) as u16,
        live_p2: game_live_p2.min(u16::MAX as u64) as u16,
        baseline_p1,
        baseline_p2,
    };

    let log = if m.logs {
        let result = if z1 >= 3 && z2 <= 2 {
            "P1 WINS"
        } else if z2 >= 3 && z1 <= 2 {
            "P2 WINS"
        } else {
            "DRAW"
        };
        let mut replay_rows = vec![format!(
            "REPLAY game {game} | {result} | final {z1}-{z2}\n\
             LIVE rows (structured log) = engine's own check verdicts\n\
             TIMELINE rows = per-turn board summary\n\
             ENTER rows = board at phase entry\n\
             other rows = chosen action\n=== TIMELINE ==="
        )];
        replay_rows.extend(timeline.iter().cloned());
        for e in &gs.structured_log {
            if e.category == "live_result" {
                replay_rows.push(format!("t{}|{}", e.turn, e.text));
            }
        }
        Some(GameLog {
            result: result.to_string(),
            z1,
            z2,
            rule_log: gs.rule_log.clone(),
            structured: replay_rows,
        })
    } else {
        None
    };

    Ok(GameRecord {
        game,
        z1,
        z2,
        turns: gs.turn_number,
        live_p1: game_live_p1,
        live_p2: game_live_p2,
        end_reason,
        game_result: gs.game_result.clone(),
        actions: action_ticks,
        end_cost_p1: stage_cost(&gs.player1, db),
        end_cost_p2: stage_cost(&gs.player2, db),
        curve,
        live_decisions,
        live_folds,
        main_phase_count,
        empty_main_count,
        outcome,
        events,
        trace,
        log,
    })
}

/// Play the whole scheduled run and fold the records into the totals the
/// report section consumes.
///
/// `--jobs 1` is exactly the historical sequential loop. `--jobs N` runs N
/// lanes that each pull the next game index off a shared counter; games can
/// finish in any order, so the merge is driven by the ORDERED list of
/// scheduled indices rather than by arrival. That is what makes the result
/// independent of scheduling: records are folded in game order, and every
/// counter is a pure sum.
fn run_and_merge(
    options: &Options,
    m: &Matchup,
    audit: &mut Option<std::fs::File>,
    game_start: u32,
) -> ArenaResult<RunStats> {
    let t0 = std::time::Instant::now();
    // Wall-clock deadline. It MUST be checked inside the lane loop: before this
    // fix, `--time` with `--jobs > 1` scheduled a flat 4096 games and played
    // every one of them, so `--time 90` ran for ~45 minutes and the flag was a
    // no-op; with `--jobs 1` it instead spun a `while elapsed < budget` loop
    // pushing indices and then played all of them, which is the same failure
    // wearing the opposite mask. A 90-second pass therefore took half an hour
    // and looked like a hang.
    let deadline: Option<std::time::Instant> = options.games.is_none().then(|| {
        let budget = options.time.unwrap_or(options.budget);
        t0 + std::time::Duration::from_secs(budget)
    });
    // A fuzz chunk carries only its own pairs; the global game number still
    // drives seeds, so the chunk's schedule starts at `game_start + 1`.
    let count = m.fuzz.map(|p| p.len() as u32).or(options.games);
    let scheduled: Vec<u32> = match count {
        Some(n) => (game_start + 1..=game_start + n).collect(),
        // Wall-clock mode: the cap is only an upper bound, the deadline is what
        // ends the run, so a fast bot buys more games and a slow one fewer.
        None => (game_start + 1..=game_start + 20_000).collect(),
    };

    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut slots: Vec<Option<GameRecord>> = (0..scheduled.len()).map(|_| None).collect();
    let lanes = options.jobs.min(scheduled.len().max(1)).max(1);
    if lanes <= 1 {
        for (slot, &game) in slots.iter_mut().zip(&scheduled) {
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
            *slot = Some(play_game(game, m)?);
        }
    } else {
        use std::sync::atomic::Ordering;
        std::thread::scope(|scope| {
            let next = &next;
            let scheduled = &scheduled;
            let mut handles = Vec::with_capacity(lanes);
            for _ in 0..lanes {
                // The lane error is a `String`, not the binary's boxed error
                // type: `Box<dyn Error>` is not `Send`, so it cannot cross a
                // thread boundary. `play_game` uses `?` on `ArenaResult`, so
                // the conversion happens via `to_string` at the single point
                // the error leaves the lane.
                handles.push(scope.spawn(move || -> Result<Vec<(usize, GameRecord)>, String> {
                    let mut out = Vec::new();
                    loop {
                        // Stop on the wall clock, not on the index cap: several
                        // lanes can pass this check at once, so a run overshoots
                        // by at most one game per lane (documented, screening
                        // mode only).
                        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                            break;
                        }
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= scheduled.len() {
                            break;
                        }
                        match play_game(scheduled[index], m) {
                            Ok(record) => out.push((index, record)),
                            Err(error) => return Err(error.to_string()),
                        }
                    }
                    Ok(out)
                }));
            }
            // Join in spawn order so the error a caller sees is deterministic
            // (the lowest lane that failed), then place each record in its
            // scheduled slot.
            for handle in handles {
                match handle.join() {
                    Ok(Ok(records)) => {
                        for (index, record) in records {
                            slots[index] = Some(record);
                        }
                    }
                    Ok(Err(error)) => {
                        for slot in slots.iter_mut() {
                            *slot = None;
                        }
                        return Err(error);
                    }
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            Ok(())
        })?;
    }

    let secs = t0.elapsed().as_secs_f64();
    let mut stats = RunStats {
        games: 0,
        wins: [0, 0],
        draws: 0,
        real_draws: 0,
        stall_draws: 0,
        stuck_ends: 0,
        timeout_ends: 0,
        final_hist: std::collections::BTreeMap::new(),
        total_actions: 0,
        total_turns: 0,
        live_decisions: 0,
        live_folds: 0,
        live_phases_p1: 0,
        live_phases_p2: 0,
        curve_p1: StageCostCurve::new(),
        curve_p2: StageCostCurve::new(),
        end_cost_p1: 0,
        end_cost_p2: 0,
        main_phase_count: 0,
        empty_main_count: 0,
        outcome_rows: Vec::with_capacity(scheduled.len()),
        trace_rows: Vec::new(),
        secs,
    };
    if options.trace {
        stats.trace_rows.push(
            "game,turn,phase,player,action_type,card_no,live_p1,live_p2,success_p1,success_p2"
                .into(),
        );
    }
    for slot in slots.into_iter() {
        let Some(mut record) = slot else { continue };
        stats.games += 1;
        stats.total_actions += record.actions;
        stats.total_turns += u64::from(record.turns);
        stats.live_decisions += u64::from(record.live_decisions);
        stats.live_folds += u64::from(record.live_folds);
        stats.main_phase_count += record.main_phase_count;
        stats.empty_main_count += record.empty_main_count;
        stats.live_phases_p1 += record.live_p1 as u64;
        stats.live_phases_p2 += record.live_p2 as u64;
        stats.end_cost_p1 += i64::from(record.end_cost_p1);
        stats.end_cost_p2 += i64::from(record.end_cost_p2);
        // `record.curve` is (turn, cost_p1, cost_p2) in turn order; the
        // sequential loop recorded p1 and p2 in the same iteration, so fold
        // both here and the per-turn sums match.
        for &(turn, cost_p1, cost_p2) in &record.curve {
            stats.curve_p1.record(turn, cost_p1);
            stats.curve_p2.record(turn, cost_p2);
        }
        let (z1, z2) = (record.z1, record.z2);
        stats
            .final_hist
            .entry((z1 as u8, z2 as u8))
            .and_modify(|c| *c += 1)
            .or_insert(1);
        if z1 >= 3 && z2 <= 2 {
            stats.wins[0] += 1;
        } else if z2 >= 3 && z1 <= 2 {
            stats.wins[1] += 1;
        } else {
            stats.draws += 1;
            if z1 >= 3 && z2 >= 3 {
                stats.real_draws += 1;
            } else {
                stats.stall_draws += 1;
            }
        }
        if matches!(record.game_result, GameResult::Ongoing) {
            stats.stuck_ends += 1;
        }
        if record.end_reason == "game_timeout" {
            stats.timeout_ends += 1;
        }
        stats.outcome_rows.push(record.outcome);
        // Fold this game's buffered audit rows into the stream in game order.
        // `events` holds game_start, the decision rows and game_end in
        // emission order; draining them here, against the run's scheduled
        // order, is what makes the audit file byte-identical to the
        // sequential one even though parallel lanes finish out of order.
        if !record.events.is_empty() {
            for value in &mut record.events {
                emit(audit, value)?;
            }
        }
        // The log writer borrows the record, so it runs before `record.trace`
        // is moved into the run's trace stream.
        if let Some(ref log) = record.log {
            write_game_log(options, &stats, &record, log)?;
        }
        stats.trace_rows.append(&mut record.trace);
    }
    Ok(stats)
}

/// `--logs` writing, done at merge time because the header line carries the
/// running win totals, which only exist after the prefix of records has been
/// folded.
fn write_game_log(
    _options: &Options,
    stats: &RunStats,
    record: &GameRecord,
    log: &GameLog,
) -> ArenaResult<()> {
    let dir = std::path::Path::new("../test_output/arena_logs");
    let mut out = format!(
        "game {} | {}({}) vs {}({}) | final success {}-{} | {}\n=== RULE LOG ===\n",
        record.game,
        _options.p1.name(),
        stats.wins[0],
        _options.p2.name(),
        stats.wins[1],
        log.z1,
        log.z2,
        log.result
    );
    for line in &log.rule_log {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("=== STRUCTURED (turn|player|category|text) ===\n");
    out.push_str(&log.structured.join("\n"));
    out.push('\n');
    std::fs::write(dir.join(format!("game_{:03}.txt", record.game)), out)?;
    if _options.trace {
        let mut replay = log.structured.join("\n");
        replay.push('\n');
        replay.push_str("=== EVENTS ===\n");
        replay.push_str(&record.trace.join("\n"));
        replay.push('\n');
        std::fs::write(dir.join(format!("replay_game_{:03}.txt", record.game)), replay)?;
    }
    Ok(())
}

// -- Batch matchups: decks as data -------------------------------------------
//
// Normal arena runs resolve decks by *filename* under web_ui/decks. A search
// that evaluates hundreds of generated decks therefore has to write temp
// files and spawn a process per candidate: ~1s of startup plus a full card-DB
// load for every single evaluation. This mode takes the decklists as JSON
// instead, so one process loads the database once and plays every job.
//
// Job file shape:
//   {"defaults": {"p1":"v15","p2":"v15","games":40,"seed":11,"jobs":12},
//    "jobs": [{"id":"cand_3","deck1":["PL!S-...", ...],"deck2":{...}}]}
// A deck is either a flat array of card numbers or {card_no: quantity}.
// Per-job p1/p2/games/seed/jobs override the defaults.
// One compact JSON result line is printed per job, flushed immediately, so a
// long search can read results as they finish.

fn batch_deck_numbers(v: &Value) -> ArenaResult<Vec<String>> {
    match v {
        Value::Array(items) => items
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "batch deck entries must be card-number strings".into())
            })
            .collect(),
        Value::Object(map) => {
            let mut out = Vec::new();
            for (card_no, qty) in map {
                let n = qty.as_u64().ok_or_else(|| {
                    format!("batch deck quantity for {card_no} must be an integer")
                })?;
                for _ in 0..n {
                    out.push(card_no.clone());
                }
            }
            Ok(out)
        }
        _ => Err("batch deck must be an array of card numbers or {card_no: qty}".into()),
    }
}

fn batch_bot(name: &str) -> ArenaResult<BotKind> {
    if !BotKind::ALL.contains(&name) {
        return Err(format!("unknown bot in batch job: {name}; expected {}", BotKind::ALL.join(", ")).into());
    }
    Ok(BotKind::parse(name))
}

fn run_batch_jobs(options: &Options) -> ArenaResult<()> {
    let path = options
        .batch
        .as_ref()
        .ok_or_else(|| "batch mode needs --batch PATH".to_string())?;
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let jobs = doc
        .get("jobs")
        .and_then(Value::as_array)
        .ok_or_else(|| "batch file needs a \"jobs\" array".to_string())?;
    let defaults = doc.get("defaults").cloned().unwrap_or_else(|| json!({}));

    let def_str = |k: &str, fallback: &str| -> String {
        defaults.get(k).and_then(Value::as_str).unwrap_or(fallback).to_string()
    };
    let def_num = |k: &str, fallback: u64| -> u64 {
        defaults.get(k).and_then(Value::as_u64).unwrap_or(fallback)
    };
    let p1_name = def_str("p1", options.p1.name());
    let p2_name = def_str("p2", options.p2.name());
    let def_games = def_num("games", options.games.unwrap_or(40) as u64) as u32;
    let def_seed = def_num("seed", options.seed as u64) as u32;
    let def_jobs = def_num("jobs", options.jobs as u64) as usize;

    // One pristine database; each job gets its own CoW clone. Sharing a single
    // mutable database across jobs accumulated every job's card copies in one
    // i16 id space and OVERFLOWED it after ~200 jobs (measured: a 500-job smoke
    // panicked at `create_copy` with duplicated ids - `[DECK_DUP]` - and then
    // an add overflow). Cloning resets `next_id` per job at the cost of one
    // deep clone on the job's first `create_copy`.
    let pristine = fresh_database();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for job in jobs {
        let mut db = pristine.clone();
        let id = job.get("id").and_then(Value::as_str).unwrap_or("");
        let d1v = job
            .get("deck1")
            .or_else(|| job.get("deck"))
            .ok_or_else(|| format!("batch job {id} has no deck1"))?;
        let d2v = job
            .get("deck2")
            .ok_or_else(|| format!("batch job {id} has no deck2"))?;
        let n1 = batch_deck_numbers(d1v)?;
        let n2 = batch_deck_numbers(d2v)?;
        let p1 = batch_bot(job.get("p1").and_then(Value::as_str).unwrap_or(p1_name.as_str()))?;
        let p2 = batch_bot(job.get("p2").and_then(Value::as_str).unwrap_or(p2_name.as_str()))?;
        let g = job.get("games").and_then(Value::as_u64).map(|x| x as u32).unwrap_or(def_games);
        let s = job.get("seed").and_then(Value::as_u64).map(|x| x as u32).unwrap_or(def_seed);
        let j = job.get("jobs").and_then(Value::as_u64).map(|x| x as usize).unwrap_or(def_jobs);

        let copy_id_base = db.next_id;
        let (t1, t2) = build_templates(&mut db, &n1, &n2);
        let job_options = Options {
            p1,
            p2,
            mix: None,
            budget: options.budget,
            time: None,
            game_timeout: options.game_timeout,
            jobs: j,
            games: Some(g),
            seed: s,
            deck: id.to_string(),
            audit: None,
            snapshots: None,
            compare: None,
            outcomes: None,
            aivat: false,
            vs: None,
            deck2: None,
            trace: false,
            logs: false,
            check_p: false,
            fuzz_decks: false,
            env: Vec::new(),
            batch: None,
            replay: None,
        };
        let m = Matchup {
            db: &db,
            t1: &t1,
            t2: &t2,
            p1_kind: p1,
            p2_kind: p2,
            mix: job_options.mix.as_deref(),
            neural: None,
            base_seed: s,
            game_timeout: options.game_timeout,
            audit_on: false,
            aivat: false,
            trace: false,
            logs: false,
            snapshots: None,
            deck_name: id,
            deck_nums1: &n1,
            deck_nums2: &n2,
            copy_id_base,
            fuzz: None,
            fuzz_start: 0,
        };
        let mut audit = None;
        let stats = run_and_merge(&job_options, &m, &mut audit, 0)?;
        let outcomes: Vec<Value> = stats
            .outcome_rows
            .iter()
            .map(|r| json!([r.engine_seed, r.result, r.z1, r.z2, r.turns]))
            .collect();
        // serde_json is built with `default-features = false, features = ["alloc"]`,
        // so `to_writer` (std-only) is unavailable here. Serialize to a String
        // and write the bytes instead.
        let record = serde_json::to_string(&json!({
            "id": id,
            "games": stats.games,
            "w": stats.wins[0],
            "l": stats.wins[1],
            "draws": stats.draws,
            "stall": stats.stall_draws,
            "secs": stats.secs,
            "outcomes": outcomes,
        }))?;
        out.write_all(record.as_bytes())?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

fn main() -> ArenaResult<()> {
    // Surface `log::debug!` diagnostics when RUST_LOG is set. Silent by default
    // (env_logger defaults to error level), so recorded arena numbers are
    // unchanged; this only makes the engine's permanent debug lines readable in
    // standalone replay runs, which have no test harness to install a logger.
    #[cfg(feature = "env_logger")]
    let _ = env_logger::Builder::from_env(env_logger::Env::default()).try_init();
    // Training default: strip Action display strings + log materialization.
    // `--logs` (options.logs) keeps engine logs for arena file dumps.
    // Web path never enters this binary.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env_games = std::env::var("ARENA_GAMES").ok();
    let options = Options::parse(&args, env_games.as_deref())?;
    // `--check-p` is a front-end for the `V7_CHECK_P` gate the live-set
    // telemetry reads. Set it here, before any game runs, so the flag and the
    // env var cannot disagree: a run that asked for the lines and did not get
    // them would otherwise look like a run where nothing was decided.
    if options.check_p {
        // SAFETY: single-threaded, and set before any game state exists.
        unsafe { std::env::set_var("V7_CHECK_P", "1") };
    }
    for (key, value) in &options.env {
        // SAFETY: single-threaded, and set before any game state exists.
        unsafe { std::env::set_var(key, value) };
    }
    // Echo what is actually set, so a run's report carries the switches that
    // produced it. A number whose mechanism is unrecoverable from the log is a
    // number that cannot be checked later.
    if !options.env.is_empty() {
        let pairs: Vec<String> = options
            .env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        eprintln!("ARENA env: {}", pairs.join(" "));
    }
    if options.jobs > 1 {
        // Whole-game lanes already fill the machine. The per-decision search
        // pools default to available_parallelism-1 (11 here), so 12 lanes
        // would spawn 12*11 = 132 threads on 12 cores for no throughput and
        // real oversubscription. `jobs` in both pools only changes speed
        // (run_batch re-seeds the engine RNG per rollout item, so results are
        // independent of the split), which is why forcing 1 here is safe for
        // the numbers. An explicit value from the caller still wins.
        for key in ["V9_JOBS", "V7_ISMCTS_JOBS", "V18_JOBS"] {
            if std::env::var_os(key).is_none() {
                // SAFETY: single-threaded here; the lanes are spawned later.
                unsafe { std::env::set_var(key, "1") };
            }
        }
        eprintln!(
            "ARENA lanes={} (nested search pools pinned to 1 unless already set)",
            options.jobs
        );
    }
    rabuka_engine::core::runtime_flags::set_action_display(false);
    rabuka_engine::core::runtime_flags::set_logging_enabled(options.logs || options.audit.is_some());
    if let Some(path) = options.replay.clone() {
        // Replay mode: the deal is rebuilt from the failure file, not from the
        // CLI, so the option's other arguments are ignored by design.
        let mut db = fresh_database();
        return replay_failure(&path, &mut db);
    }
    if options.batch.is_some() {
        return run_batch_jobs(&options);
    }
    if let Some(path) = &options.compare {
        return compare_path(path);
    }
    if let Some(path) = &options.snapshots {
        std::fs::create_dir_all(path)?;
        eprintln!("SNAPSHOTS: full hidden state, offline exact-state debugging only; seed % 5 == 0 is held out; cap 20/game");
    }
    let p1_kind = options.p1;
    let p2_kind = options.p2;
    let mut neural = if p1_kind == BotKind::Neural || p2_kind == BotKind::Neural {
        let path = std::env::var("NEURAL_WEIGHTS").map_err(|_| {
            "NEURAL_WEIGHTS must point to a schema-v3 policy weights file".to_string()
        })?;
        let mut network = PolicyNet::new();
        network
            .load_weights(&path)
            .map_err(|error| format!("load NEURAL_WEIGHTS {path}: {error}"))?;
        Some(network)
    } else {
        None
    };
    let trace = options.trace;
    let logs = options.logs;
    let deck_name = &options.deck;
    // With whole-game lanes, the only thing the audit stream flushes is the
    // run header and trailer; the per-game events are buffered inside each
    // game and written in game order by the merge step, so the file is byte-
    // identical to the sequential one even though games finish out of order.
    let mut audit = options
        .audit
        .as_ref()
        .map(std::fs::File::create)
        .transpose()?;
    if logs {
        std::fs::create_dir_all("../test_output/arena_logs")?;
    }
    if (audit.is_some() || options.snapshots.is_some())
        && !options.fuzz_decks
        && !std::path::Path::new("../web_ui/decks")
            .join(format!("{deck_name}.txt"))
            .is_file()
    {
        return Err(
            format!("audit/snapshots require an existing deck file: {deck_name}.txt").into(),
        );
    }
    emit(
        &mut audit,
        &json!({
            "event": "run_start", "schema_version": 1,
            "bots": [p1_kind.name(), p2_kind.name()], "deck": deck_name,
            "games": options.games, "base_seed": options.seed,
            "iteration_cap_per_game": 600, "same_turn_iteration_cap": 200,
            "card_stats": "printed/base, not effective modifiers",
            "identity_note": "card_no is authoritative; card_id can differ across builds for same-number sibling prints (R+/P/P+/SEC)",
            "visibility": "each row is private to policy_player; opponent snapshot contains stage and success only; non-visible action card identities are redacted",
            "rng_limitations": "engine global RNG and arena LCG reseeded before each deal; engine RNG checkpoint restored immediately after every policy call; no cross-build replay determinism guarantee",
        }),
    )?;

    let kind_name = |k: BotKind| k.name();

    let mut db = fresh_database();
    let copy_id_base = db.next_id;
    // `--fuzz-decks`: one seeded legal decklist pair per game, sampled from
    // the full pool BEFORE any copy ids are handed out (the pool must not see
    // template copies). Templates are built a bounded chunk at a time below:
    // building all 400 up front handed out ~57k per-copy ids and overflowed
    // the i16 id space long before the first game.
    let fuzz_decklists: Vec<(Vec<String>, Vec<String>)> = if options.fuzz_decks {
        let games = options.games.expect("--fuzz-decks requires --games N");
        let (member_pool, live_pool) = fuzz_pool(&db);
        eprintln!(
            "ARENA fuzz-decks: {} seeded deck pairs from {} member bases + {} live bases (48M+12L each, <=4/base)",
            games,
            member_pool.len(),
            live_pool.len()
        );
        (1..=games)
            .map(|g| {
                (
                    fuzz_seat_decklist(&member_pool, &live_pool, options.seed, g, 0),
                    fuzz_seat_decklist(&member_pool, &live_pool, options.seed, g, 1),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let (nums, nums2) = if options.fuzz_decks {
        fuzz_decklists[0].clone()
    } else {
        let (nums, nums2) = seat_decklists(
            deck_name,
            options.deck2.as_deref(),
            &|name: &str| load_deck(name),
            &|name: &str| -> ArenaResult<Vec<String>> {
                // A missing deck file is a hard error, never a synthesized list:
                // a typo used to measure a different game than the one named.
                let path = std::path::Path::new("../web_ui/decks").join(format!("{name}.txt"));
                if !path.is_file() {
                    return Err(format!(
                        "unknown decklist {name}; no {}. Available: {}",
                        path.display(),
                        std::fs::read_dir("../web_ui/decks")
                            .map(|entries| {
                                entries
                                    .filter_map(|e| e.ok())
                                    .map(|e| e.file_name().to_string_lossy().to_string())
                                    .filter(|f| f.ends_with(".txt"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default()
                    )
                    .into());
                }
                Ok(load_deck(name))
            },
        )?;
        eprintln!(
            "ARENA deck={} entries={} distinct={}",
            deck_name,
            nums.len(),
            nums.iter().collect::<std::collections::HashSet<_>>().len()
        );
        if nums2 != nums {
            eprintln!(
                "ARENA deck2={} entries={} distinct={}  (ASYMMETRIC: seat1 and seat2 differ)",
                options.deck2.as_deref().unwrap_or(""),
                nums2.len(),
                nums2.iter().collect::<std::collections::HashSet<_>>().len()
            );
        }
        (nums, nums2)
    };
    // Fuzz chunks own their templates; the non-fuzz path shares one pair for
    // every game, so it is built here exactly as before.
    let shared_templates = if options.fuzz_decks {
        None
    } else {
        Some(build_templates(&mut db, &nums, &nums2))
    };
    if let Some(ref mut network) = neural {
        if network.card_attrs.iter().all(|&x| x == 0.0) {
            network.attach_card_db(&db);
        }
    }

    // Fixed-n runs are reproducible and pairable; wall-clock runs are not.
    // Say so loudly rather than letting a number escape without its caveat.
    if options.games.is_none() {
        eprintln!(
            "ARENA WARNING: no --games given, so this run stops on a {}-second wall clock.\n\
             \x20           Game count will differ between runs, results are NOT reproducible,\n\
             \x20           and no paired significance test is possible. Pass --games N.",
            options.time.unwrap_or(options.budget)
        );
    }
    let mut totals = RunStats::empty();
    if options.fuzz_decks {
        // Each game needs 72 per-copy ids per seat (48 members + 12 lives +
        // 12 energy). Cap the chunk well below i16::MAX so a long run never
        // exhausts the id space; ids are recycled after each chunk.
        const COPIES_PER_GAME: i16 = 144;
        const CHUNK_CAP: u32 = 128;
        let games = options.games.expect("--fuzz-decks requires --games N");
        let mut start = 0u32;
        while start < games {
            let base = db.next_id;
            let room = (i16::MAX - base) / COPIES_PER_GAME;
            let count = (games - start).min(CHUNK_CAP.min(room.max(1) as u32));
            let pairs: Vec<FuzzPair> = fuzz_decklists[start as usize..(start + count) as usize]
                .iter()
                .map(|(n1, n2)| {
                    let copy_base = db.next_id;
                    let (t1, t2) = build_templates(&mut db, n1, n2);
                    FuzzPair {
                        t1,
                        t2,
                        nums1: n1.clone(),
                        nums2: n2.clone(),
                        copy_base,
                    }
                })
                .collect();
            let matchup = Matchup {
                db: &db,
                t1: &pairs[0].t1,
                t2: &pairs[0].t2,
                p1_kind,
                p2_kind,
                mix: options.mix.as_deref(),
                neural: neural.as_ref(),
                base_seed: options.seed,
                game_timeout: options.game_timeout,
                audit_on: options.audit.is_some(),
                aivat: options.aivat,
                trace,
                logs,
                snapshots: options.snapshots.as_deref(),
                deck_name,
                deck_nums1: &pairs[0].nums1,
                deck_nums2: &pairs[0].nums2,
                copy_id_base: base,
                fuzz: Some(&pairs),
                fuzz_start: start,
            };
            totals += run_and_merge(&options, &matchup, &mut audit, start)?;
            // All game states from this chunk are folded into `totals`; their
            // copy ids are now free for the next chunk's templates.
            Arc::make_mut(&mut db).truncate_copies(base);
            start += count;
        }
    } else {
        let (t1, t2) = shared_templates
            .as_ref()
            .expect("non-fuzz path builds shared templates");
        let matchup = Matchup {
            db: &db,
            t1,
            t2,
            p1_kind,
            p2_kind,
            mix: options.mix.as_deref(),
            neural: neural.as_ref(),
            base_seed: options.seed,
            game_timeout: options.game_timeout,
            audit_on: options.audit.is_some(),
            aivat: options.aivat,
            trace,
            logs,
            snapshots: options.snapshots.as_deref(),
            deck_name,
            deck_nums1: &nums,
            deck_nums2: &nums2,
            copy_id_base,
            fuzz: None,
            fuzz_start: 0,
        };
        totals = run_and_merge(&options, &matchup, &mut audit, 0)?;
    }
    let RunStats {
        games,
        wins,
        draws,
        real_draws,
        stall_draws,
        stuck_ends,
        timeout_ends,
        final_hist,
        total_actions,
        total_turns,
        live_decisions,
        live_folds,
        live_phases_p1,
        live_phases_p2,
        curve_p1,
        curve_p2,
        end_cost_p1,
        end_cost_p2,
        main_phase_count,
        empty_main_count,
        outcome_rows,
        trace_rows,
        secs,
    } = totals;

    if std::env::var_os("ARENA_BRIEF").is_some() {
        // `nocontest` is on this line, not buried in the draw-types block,
        // because a bot can break the game rather than lose it. A configuration
        // that ends 71% of games in an engine-terminated 0-0 still prints a
        // plausible win/loss line over the remaining 29% — and that line is
        // what a sweep reads. It was measured doing exactly that: a config
        // scoring a healthy-looking 191-209 at n=400 while 2130 of 3000 games
        // at n=3000 were no-contests at a median of two turns. The n=400 cell
        // was clean and the n=3000 cell was not, on the same switch, and the
        // only way to have known at the time was this number.
        println!(
            "RESULT {} vs {} | {} - {} | {} draws ({:.1}% nocontest) | {} actions | {:.2} turns",
            kind_name(p1_kind),
            kind_name(p2_kind),
            wins[0],
            wins[1],
            draws,
            100.0 * stall_draws as f64 / games.max(1) as f64,
            total_actions,
            total_turns as f64 / games.max(1) as f64,
        );
    } else {
        println!(
            "{} vs {}  E{} games in {:.1}s ({:.1} gps)\nP1({}) {} - P2({}) {} - draws {}\ntotal actions {} | avg turns/game {:.1}",
            kind_name(p1_kind),
            kind_name(p2_kind),
            games,
            secs,
            games as f64 / secs,
            kind_name(p1_kind),
            wins[0],
            kind_name(p2_kind),
            wins[1],
            draws,
            total_actions,
            total_turns as f64 / games.max(1) as f64,
        );
    }
    // Everything below is descriptive context for a human reading one run.
    // In a sweep each cell is one line and this is forty. Skipped under
    // `--brief`; the numbers are still collected, just not printed, so a
    // follow-up run without the flag can still report them.
    if std::env::var_os("ARENA_BRIEF").is_none() {
        let mut hist_lines: Vec<String> = final_hist
            .iter()
            .map(|((a, b), c)| format!("    final success {a}-{b}: {c} game(s)"))
            .collect();
        hist_lines.sort();
        println!(
            "DRAW TYPES: real 3-3 draws={} | stall/no-contest draws={} | stuck/iteration-cap ends={} | game timeouts={}",
            real_draws, stall_draws, stuck_ends, timeout_ends,
        );
        println!("FINAL SCORE HISTOGRAM (success_p1-success_p2 : count):");
        for l in hist_lines {
            println!("{l}");
        }
        let empty_main_rate = if main_phase_count > 0 {
            empty_main_count as f64 / main_phase_count as f64
        } else {
            0.0
        };
        let live_fold_rate = if live_decisions > 0 {
            live_folds as f64 / live_decisions as f64
        } else {
            0.0
        };
        println!(
            "DO-NOTHING telemetry: empty Main phases {}/{} = {:.1}% | live-set fold {}/{} = {:.1}%",
            empty_main_count,
            main_phase_count,
            empty_main_rate * 100.0,
            live_folds,
            live_decisions,
            live_fold_rate * 100.0,
        );
        report_health(
            &outcome_rows,
            live_phases_p1,
            live_phases_p2,
            &curve_p1,
            &curve_p2,
            (end_cost_p1, end_cost_p2),
        );
    }
    if let Some(path) = &options.outcomes {
        write_outcomes(path, &outcome_rows)?;
        eprintln!("outcomes written to {}", path.display());
    }
    if let Some(path) = &options.vs {
        let baseline = read_outcomes(path)?;
        let label = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        println!();
        report_paired(&baseline, &outcome_rows, &label);
    }
    if trace {
        let path = std::path::Path::new("../test_output/bot_arena_trace.csv");
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, trace_rows.join("\n") + "\n")?;
        eprintln!("trace written to {}", path.display());
    }
    emit(&mut audit, &json!({"event": "run_end", "games": games}))?;
    // Solver self-time table. Only populated in a `--features profiling` build
    // (the timers are compiled out otherwise), so this prints nothing in a
    // normal release run. Use `--jobs 1` for meaningful attribution.
    #[cfg(feature = "profiling")]
    rabuka_engine::timer::print_results();
    Ok(())
}