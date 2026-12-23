//! Reach-weight probe over a decision log.
//!
//! Reads a log written by `bot_replay --dump-states`, re-scores the logged
//! decisions in determinized worlds with the v8 model, and prints per-seat
//! reach weights plus their effective sample size. This is the sanity check
//! before any weighted `V16_DAG_WORLDS` screen: a tiny ESS means reach
//! weighting would collapse onto one world and the screen would measure noise.
//!
//! No model is trained and no game is played here.
//!
//! Usage: reach_probe <decision-log> [particles] [temperature] [seed]

use std::path::Path;

use rabuka_engine::bin_common::fresh_database;
use rabuka_engine::bot::reach::{
    calibrate_temperature, effective_sample_size, normalized_weights,
    per_decision_mixture_log_likelihoods, reach_log_likelihoods, read_decision_log,
    score_baseline, PolicyModel,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: reach_probe <decision-log> [particles] [temperature] [seed]");
        std::process::exit(2);
    }
    // OSFP mode: `--osfp MATRIXFILE` weights a league payoff matrix by
    // optimistic smooth fictitious play and prints the equilibrium mixture
    // and its Nash gap. Needs no game data, so it runs before the log read.
    if let Some(pos) = args.iter().position(|a| a == "--osfp") {
        use rabuka_engine::bot::solver::matrix_game::solve_osfp;
        let path = args.get(pos + 1).ok_or("--osfp needs a matrix file")?;
        let text = std::fs::read_to_string(path)?;
        let m: Vec<Vec<f64>> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                l.split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.parse::<f64>().map_err(|e| e.to_string()))
                    .collect::<Result<Vec<f64>, String>>()
            })
            .collect::<Result<Vec<Vec<f64>>, String>>()
            .map_err(|e| format!("bad matrix: {e}"))?;
        let iters: usize = args
            .iter()
            .position(|a| a == "--osfp-iters")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(2_000);
        let temp: f64 = args
            .iter()
            .position(|a| a == "--osfp-temp")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.1);
        let s = solve_osfp(&m, iters, temp);
        let fmt = |v: &[f64]| v.iter().map(|w| format!("{w:.4}")).collect::<Vec<_>>().join(" ");
        println!("rows {} iters {} temp {}", m.len(), iters, temp);
        println!("row weights: {}", fmt(&s.row));
        println!("col weights: {}", fmt(&s.col));
        println!("nash gap {:.6} value {:.4}", s.gap, s.value);
        return Ok(());
    }
    let records = read_decision_log(Path::new(&args[0]))?;
    let particles: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    let temperature: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.25);
    let seed: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let db = fresh_database();
    // Value-head mode: `--value-head PATH` fits the linear head on the even
    // half of an RBVT dataset and reports held-out MSE against the baseline.
    if let Some(pos) = args.iter().position(|a| a == "--value-head") {
        use rabuka_engine::bot::reach;
        let path = args.get(pos + 1).ok_or("--value-head needs a path")?;
        let targets = reach::read_value_targets(Path::new(path))?;
        let (train, eval) = reach::split_value_targets(&targets);
        let baseline = reach::fit_value_baseline(&train);
        // Small step: real feature vectors have larger norms than the one-hot
        // unit test, and a big step diverges to inf.
        let head = reach::train_linear_value_head(&train, 2_000, 0.02);
        println!(
            "targets {} (train {} eval {})",
            targets.len(),
            train.len(),
            eval.len()
        );
        println!(
            "eval MSE  per-action baseline : {:.5}",
            reach::value_baseline_mse(&eval, &baseline)
        );
        println!("eval MSE  linear value head   : {:.5}", head.mse(&eval));
        if let Some(pos) = args.iter().position(|a| a == "--save-head") {
            if let Some(out) = args.get(pos + 1) {
                reach::write_value_head(Path::new(out), &head)?;
                println!("saved head to {out}");
            }
        }
        return Ok(());
    }
    // Policy-head mode: `--policy-head PATH` regret-matches the grouped RBVT
    // root values into policy targets, fits the linear softmax head on the even
    // half of the decisions and reports held-out cross-entropy and accuracy.
    if let Some(pos) = args.iter().position(|a| a == "--policy-head") {
        use rabuka_engine::bot::reach;
        let path = args.get(pos + 1).ok_or("--policy-head needs a path")?;
        let targets = reach::read_value_targets(Path::new(path))?;
        let examples = reach::policy_targets_from_values(&targets);
        // Split whole decisions, not records: a decision's records must not
        // straddle train and eval.
        let train: Vec<_> = examples.iter().step_by(2).cloned().collect();
        let eval: Vec<_> = examples.iter().skip(1).step_by(2).cloned().collect();
        let uniform_ce = if eval.is_empty() {
            0.0
        } else {
            eval.iter()
                .map(|e| (e.actions.len().max(1) as f64).ln())
                .sum::<f64>()
                / eval.len() as f64
        };
        let epochs: usize = args
            .iter()
            .position(|a| a == "--policy-epochs")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(2_000);
        let lr: f64 = args
            .iter()
            .position(|a| a == "--policy-lr")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.02);
        let head = reach::train_linear_policy_head(&train, epochs, lr);
        println!(
            "policy examples {} (train {} eval {}) epochs {} lr {}",
            examples.len(),
            train.len(),
            eval.len(),
            epochs,
            lr
        );
        println!("eval CE  uniform baseline  : {:.5}", uniform_ce);
        println!("eval CE  linear policy head : {:.5}", head.cross_entropy(&eval));
        println!("eval argmax accuracy       : {:.3}", head.accuracy(&eval));
        if let Some(pos) = args.iter().position(|a| a == "--save-policy-head") {
            if let Some(out) = args.get(pos + 1) {
                reach::write_policy_head(Path::new(out), &head)?;
                println!("saved policy head to {out}");
            }
        }
        return Ok(());
    }
    // Producer mode: `--emit-worlds PATH [seat [decision]]` writes an RBWS
    // world set for one logged decision so the DAG screen has something fixed
    // to read.
    if let Some(pos) = args.iter().position(|a| a == "--emit-worlds") {
        let path = args
            .get(pos + 1)
            .ok_or("--emit-worlds needs a path")?;
        let seat: u8 = args.get(pos + 2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let decision: usize = args.get(pos + 3).and_then(|s| s.parse().ok()).unwrap_or(0);
        // The DAG branch only runs in Main, so emit from Main decisions only:
        // the index counts this seat's Main decisions.
        let record = records
            .iter()
            .filter(|r| {
                r.seat == seat
                    && r.actions.len() >= 2
                    && matches!(
                        r.observation.current_phase,
                        rabuka_engine::game_state::Phase::Main
                    )
            })
            .nth(decision)
            .ok_or("Main decision index out of range for that seat")?;
        let worlds = rabuka_engine::bot::reach::world_set_at_decision(
            record,
            particles.max(2),
            seed,
            &db,
            PolicyModel::V8Static,
            temperature,
        );
        rabuka_engine::bot::reach::write_world_set(Path::new(path), &worlds)?;
        println!(
            "wrote {} worlds to {path} (seat {seat}, decision {decision}, weight range [{:.4}, {:.4}])",
            worlds.len(),
            worlds.iter().map(|w| w.weight).fold(f64::INFINITY, f64::min),
            worlds.iter().map(|w| w.weight).fold(f64::NEG_INFINITY, f64::max)
        );
        return Ok(());
    }
    println!(
        "log {} decisions (seat0 {}, seat1 {}) particles={} temperature={} seed={}",
        records.len(),
        records.iter().filter(|r| r.seat == 0).count(),
        records.iter().filter(|r| r.seat == 1).count(),
        particles,
        temperature,
        seed
    );
    for seat in 0..2u8 {
        // The AIVAT-style control-variate baseline for this seat's game.
        let baseline = score_baseline(&records, seat);
        let ll = reach_log_likelihoods(&records, seat, particles, temperature, seed, &db);
        let w = normalized_weights(&ll);
        let ess = effective_sample_size(&w);
        let w_min = w.iter().copied().fold(f64::INFINITY, f64::min);
        let w_max = w.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let ll_min = ll.iter().copied().fold(f64::INFINITY, f64::min);
        let ll_max = ll.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        println!(
            "seat {seat}: baseline {baseline:.3}  ESS {ess:.2}/{particles}  weight [{w_min:.4}, {w_max:.4}]  loglik [{ll_min:.3}, {ll_max:.3}]"
        );
    }
    // Wide on purpose: v15's leaf values are on a different scale from v8's
    // heuristic scores, and an edge-of-grid optimum means "flatten to uniform".
    let grid = [
        0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1024.0,
    ];
    for seat in 0..2u8 {
        match calibrate_temperature(
            &records,
            seat,
            particles,
            seed,
            &db,
            &grid,
            PolicyModel::V8Static,
        ) {
            Some(c) => println!(
                "seat {seat}: calibrated T={:.2}  train LL {:.3}  heldout LL {:.3}  heldout ESS {:.2}/{particles} ({} decisions)",
                c.temperature, c.train_mean_ll, c.heldout_mean_ll, c.heldout_ess, c.heldout_decisions
            ),
            None => println!("seat {seat}: not enough scorable decisions to calibrate"),
        }
    }
    // Own-policy check: same decisions, same seed, only the scorer changes.
    // v15-leaf is the expensive one (execute every action, price with v15's
    // own leaf), so the cap defaults to a handful of decisions.
    let cap: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(4);
    // v15's leaf is a MAIN evaluator, so both models are compared on the same
    // plain Main decision set. Choice prompts are excluded: they are answered by
    // the choice evaluator, so a static Main score assigns them ~0 probability
    // and every comparison would just read the likelihood floor.
    let main_records: Vec<_> = records
        .iter()
        .filter(|r| {
            matches!(r.observation.current_phase, rabuka_engine::game_state::Phase::Main)
                && !r.observation.pending_choice
        })
        .cloned()
        .collect();
    for seat in 0..2u8 {
        let a = per_decision_mixture_log_likelihoods(
            &main_records, seat, particles, seed, &db, PolicyModel::V8Static, cap,
        );
        let b = per_decision_mixture_log_likelihoods(
            &main_records, seat, particles, seed, &db, PolicyModel::V15Leaf, cap,
        );
        let mean = |v: &[f64]| {
            if v.is_empty() {
                f64::NAN
            } else {
                v.iter().sum::<f64>() / v.len() as f64
            }
        };
        let round = |v: &[f64]| v.iter().map(|x| (x * 100.0).round() / 100.0).collect::<Vec<_>>();
        // A decision where either model floors the chosen action cannot
        // separate them; drop those pairs instead of averaging floors.
        const FLOOR: f64 = -27.0;
        let sep: Vec<(f64, f64)> = a
            .iter()
            .copied()
            .zip(b.iter().copied())
            .filter(|(x, y)| *x > FLOOR && *y > FLOOR)
            .collect();
        println!(
            "seat {seat}: per-decision mixture LL over {} decisions  v8-static {:.3} | v15-leaf {:.3}",
            a.len(), mean(&a), mean(&b)
        );
        println!("  v8-static: {:?}", round(&a));
        println!("  v15-leaf:  {:?}", round(&b));
        if sep.is_empty() {
            println!("  separable: 0 decisions (both models floor every chosen action)");
        } else {
            let sa: f64 = sep.iter().map(|p| p.0).sum::<f64>() / sep.len() as f64;
            let sb: f64 = sep.iter().map(|p| p.1).sum::<f64>() / sep.len() as f64;
            println!(
                "  separable: {} decisions  v8-static {:.3} | v15-leaf {:.3}  ({})",
                sep.len(), sa, sb,
                if sb > sa { "v15-leaf better" } else if sa > sb { "v8-static better" } else { "tie" }
            );
        }
    }
    // Same held-out split, each model calibrated at its own temperature. This
    // is the fair comparison: the two score scales are not comparable raw.
    let cal_records: Vec<_> = main_records.iter().take(12).cloned().collect();
    for (model, label) in [
        (PolicyModel::V8Static, "v8-static"),
        (PolicyModel::V15Leaf, "v15-leaf"),
    ] {
        match calibrate_temperature(&cal_records, 1, particles, seed, &db, &grid, model) {
            Some(c) => println!(
                "seat 1 [{label}]: calibrated T={:.2}  heldout LL {:.3}  heldout ESS {:.2}/{particles} ({} decisions)",
                c.temperature, c.heldout_mean_ll, c.heldout_ess, c.heldout_decisions
            ),
            None => println!("seat 1 [{label}]: not enough scorable decisions"),
        }
    }
    Ok(())
}
