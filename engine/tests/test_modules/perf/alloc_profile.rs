//! Per-operation allocation profile and regression gate.
//!
//! # Why this exists
//!
//! The repo's standing perf contract is `sim_bench --alloc` on one deck with one
//! policy, gated on `total_actions` holding fixed. Three separate optimisation
//! batches — each provably removing allocations from per-action paths — measured
//! *exactly* 5,442,137 allocations to seven significant figures. That is recorded
//! in `docs/PERF_ENGINE_OPTIMIZATION_CATALOG.md` §19.11.
//!
//! There are two candidate explanations and this module exists to distinguish
//! them:
//!
//! 1. That deck + `--policy random` simply does not exercise the code paths the
//!    catalogue targets. The suite covers far more of the engine: 4,000+ tests
//!    driving abilities, choices, triggers, and every effect family.
//! 2. `alloc calls` is not sensitive to allocator reuse at all, in which case
//!    the whole §1 measurement contract is measuring less than assumed and every
//!    number derived from it is suspect.
//!
//! So: measure allocations **per engine operation** rather than per game, on a
//! board that is set up to be representative rather than incidental. That yields
//! both a coverage answer ("does anything we optimise get exercised?") and a
//! regression gate that is ~1000x tighter than a whole-game total.
//!
//! # Gate
//!
//! `allocation_budgets` asserts per-operation ceilings measured on this exact
//! fixture: 20 for `recalculate_constants` (measured 0), 120 for
//! `generate_possible_actions` (measured 52 with display on, 15 with it off),
//! 20 for one `compute_play_cost` (measured 0). The counts are per-thread, so
//! they are deterministic under the parallel harness and the ceilings do not
//! need to absorb scheduling noise — only a real regression (a reintroduced
//! deep clone, a lost gate, a widened scan) trips them.
//!
//! # Running it
//!
//! ```text
//! cargo test --features alloc_tracker --test run_all -- --nocapture \
//!     test_modules::perf
//! ```
//!
//! Without `--features alloc_tracker` the whole file compiles to nothing, so a
//! bare `cargo test --test run_all` (what AGENTS.md mandates) is unaffected.

#![cfg(engine_alloc_tracker)]

use std::sync::{Arc, Mutex};

use rabuka_engine::alloc_counter;
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game::game_setup;

use crate::helpers::{load_real_database, TestGame};

/// Serialises the perf tests. The per-thread counter makes a delta exact, but
/// `action_display` is still process-global: the attribution test flips it off
/// and back, and a sibling measuring the same call during that window reads the
/// wrong mode (observed once: 53 instead of 52). Holding this lock in every
/// test here makes the whole module deterministic; it costs nothing because
/// these four tests are not on any hot path.
static PERF_LOCK: Mutex<()> = Mutex::new(());

fn perf_lock() -> std::sync::MutexGuard<'static, ()> {
    PERF_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Allocations made by `f`, counted **on the calling thread**.
///
/// This used to read the process-global counter, which is only sound when
/// nothing else is running. The harness runs tests in parallel, so the same
/// fixed call measured 52, 63, 73 and 168 on four runs — the delta was
/// contaminated by whichever sibling tests happened to be allocating. The
/// per-thread counter (`alloc_counter::thread_alloc_count`) makes the delta
/// exact, so these figures can be asserted tightly instead of "generously".
fn allocs_of<R>(f: impl FnOnce() -> R) -> (u64, R) {
    let before = alloc_counter::thread_alloc_count();
    let out = f();
    (alloc_counter::thread_alloc_count() - before, out)
}

/// A mid-game board: both sides holding, stage populated, energy paid, some
/// cards in the discard and waitroom. This is the shape the hot paths actually
/// run against — a fresh board exercises almost none of them, which is very
/// likely why a whole-game total is so insensitive.
fn representative_game(db: Arc<CardDatabase>) -> TestGame {
    use rabuka_engine::core::zones::MemberArea;

    let mut g = TestGame::new(db.clone());

    // Stage occupants on both sides, so constants and group filters have
    // something to resolve against. Card numbers are taken from the shipped
    // corpus (see tests/test_modules/characterization) — a typo here would
    // panic in `card_id` rather than silently weakening the fixture.
    let members = [
        "PL!HS-bp1-015-N",
        "PL!HS-pb1-023-N",
        "PL!HS-bp2-026-L",
    ];
    for (i, card_no) in members.iter().enumerate() {
        let id = g.id(card_no);
        let area = [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide][i % 3];
        let _ = g.try_play_to_stage(id, area);
    }

    // Energy, so `recalculate_constants` has active energy to read and the
    // per-unit cost paths have a `hand_count` to divide by.
    g.give_energy(4);
    g.give_energy(4);

    // A hand, which is what `generate_possible_actions` iterates and what the
    // cost-reduction quadratic is proportional to.
    for card_no in ["PL!HS-bp1-015-N", "PL!HS-pb1-023-N", "PL!HS-bp2-026-L"] {
        let id = g.id(card_no);
        g.add_to_hand(id);
    }
    let filler = g.id("PL!N-bp1-002-P");

    // Discard + waitroom, so the 30/64-element zone scans have real length.
    g.add_to_discard(filler);

    g.state.recalculate_constants();
    g
}

/// Print the profile. A report, not an assertion — its job is to make the
/// numbers visible so the budgets below can be set from evidence.
#[test]
fn allocation_profile_report() {
    let _perf = perf_lock();
    let db = load_real_database();

    // Warm the card database decode caches first: `AbilityRef::decode` runs once
    // per slot process-wide, and counting it would attribute load-time work to
    // the first measured operation.
    let mut g = representative_game(db.clone());
    let _ = g.state.player1.hand.cards.len();

    let (rc_allocs, _) = allocs_of(|| g.state.recalculate_constants());
    let (gen_allocs, actions) = allocs_of(|| game_setup::generate_possible_actions(&g.state));
    let (act_allocs, _) = allocs_of(|| game_setup::auto_advance_one(&mut g.state));

    // Cost computation for one specific hand card — this is the path §4.2
    // targets, and the one that is O(hand x stage x abilities) today.
    let cost_allocs = {
        let hand = g.state.player1.hand.cards.clone();
        let card = hand.first().copied();
        match card {
            Some(cid) => allocs_of(|| {
                rabuka_engine::ability::util::compute_play_cost(&g.state, cid, &db)
            })
            .0,
            None => 0,
        }
    };

    println!(
        "\n=== ALLOCATION PROFILE (per operation, not per game) ===\n\
         {:<34} {:>8}  {}\n\
         {:<34} {:>8}  {}\n\
         {:<34} {:>8}  {}\n\
         {:<34} {:>8}  {}\n\
         {:<34} {:>8}  {}\n\
         --------------------------------------------------\n\
         NOTE: the whole-game total on the standing 200-game bench is \
         5,442,137. Per-operation figures below are the only way to see \
         whether an optimisation moved anything.",
        "recalculate_constants", rc_allocs, "",
        "generate_possible_actions", gen_allocs, format!("({} actions)", actions.len()),
        "auto_advance_one", act_allocs, "",
        "compute_play_cost (1 hand card)", cost_allocs, "",
        "TOTAL (sum of the above)", rc_allocs + gen_allocs + act_allocs + cost_allocs, "",
    );

    // The point of the report: prove the counter is live. If `alloc_count` never
    // moves, the apparatus is broken and every budget here would pass
    // vacuously.
    //
    // NOTE what the first run of this test actually showed, because it
    // invalidated two catalogue items:
    //
    //   recalculate_constants            0 allocations
    //   compute_play_cost (1 hand card)   0 allocations
    //   auto_advance_one                  1 allocation
    //   generate_possible_actions       378 allocations (5 actions)
    //
    // `recalculate_constants` allocating ZERO is the §3.7 gate having done its
    // job — the display accumulators were never being populated on this path,
    // which is why the whole-game `alloc calls` total never moved. And
    // `compute_play_cost` allocating zero, and staying zero with ten extra
    // cards in hand, means §4.2's "worst quadratic in the generation path"
    // costs nothing in allocations and is not hand-size dependent here.
    //
    // Both were wrong because their estimates came from source structure rather
    // than measurement. See docs/PERF_ENGINE_OPTIMIZATION_CATALOG.md §20.
    //
    // READ THE MODE SPLIT BEFORE QUOTING THIS NUMBER. The figure above is
    // measured with `action_display` ON (the harness/web default) and with the
    // debug verdict buffer live, so it attributes harness work to the engine.
    // `generate_possible_actions_call_site_attribution` measures the same call
    // with `set_action_display(false)` (what every bot and `sim_bench` do):
    // 15 allocations, of which 13 are debug-verdict strings, leaving ~2 real
    // ones (the pre-sized actions Vec). Production action generation is
    // effectively allocation-free; the 60-odd display/debug allocations are
    // not on any production path.
    assert!(
        gen_allocs > 0,
        "generate_possible_actions made zero allocations — the alloc counter \
         is not wired up in this build, so every budget here would pass \
         vacuously"
    );
}

/// Regression gate. The budgets are measured values with real headroom, not
/// round numbers: the per-thread counter makes them deterministic, so a
/// reintroduced deep clone or lost gate cannot hide under noise.
#[test]
fn allocation_budgets() {
    let _perf = perf_lock();
    let db = load_real_database();
    let mut g = representative_game(db.clone());

    // Measured on the fixture (display ON, which is the harness default):
    // recalculate_constants 0, generate_possible_actions 52, compute_play_cost 0.
    // A deep `AbilityEffect` clone is ~50-100 allocations and a per-card Vec
    // rebuild is ~5-10, so these ceilings catch both.
    const RC_BUDGET: u64 = 20;
    const GEN_BUDGET: u64 = 120;
    const COST_BUDGET: u64 = 20;

    // Steady state: `recalculate_constants` is called twice per action and its
    // whole job is re-deriving a handful of small maps. Thousands of
    // allocations here means something is cloning effect or card trees again.
    let (rc, _) = allocs_of(|| g.state.recalculate_constants());
    let (rc2, _) = allocs_of(|| g.state.recalculate_constants());
    assert!(
        rc <= RC_BUDGET && rc2 <= RC_BUDGET,
        "recalculate_constants allocated {rc} then {rc2} allocations \
         (budget {RC_BUDGET}). It runs twice per action; a count this high \
         means a deep clone or a lost display/log gate has come back. See \
         PERF_ENGINE_OPTIMIZATION_CATALOG.md §3.6, §3.7, §5.1."
    );

    // Action generation: one call per action, and it is 19% of engine time.
    let (gen, actions) = allocs_of(|| game_setup::generate_possible_actions(&g.state));
    let n_actions = actions.len();
    assert!(
        gen <= GEN_BUDGET,
        "generate_possible_actions allocated {gen} allocations for {n_actions} actions \
         (budget {GEN_BUDGET}). Per-candidate `get_card_names` allocations \
         (§7.1) or a per-card ability-set rebuild (§4.2) would show here."
    );
    assert!(
        n_actions > 0,
        "representative board generated no actions — the fixture is not \
         exercising the generation path and these budgets are meaningless"
    );

    // Play cost for a single hand card: this is the §4.2 quadratic. It should
    // be O(stage x abilities), not O(hand x stage x abilities), so the number
    // should be small and, critically, should not grow with hand size.
    let hand_card = g.state.player1.hand.cards.first().copied();
    if let Some(cid) = hand_card {
        let (cost, _) =
            allocs_of(|| rabuka_engine::ability::util::compute_play_cost(&g.state, cid, &db));
        assert!(
            cost <= COST_BUDGET,
            "compute_play_cost allocated {cost} allocations for ONE hand card \
             (budget {COST_BUDGET}). This function should not allocate much at \
             all; a high number points at §4.2 or §7.1 regressing."
        );
    }
}

/// Attribute `generate_possible_actions`'s allocations to their call sites,
/// in BOTH display modes.
///
/// This is the instrumentation the engine audit asked for and nobody had run:
/// ENGINE_AUDIT_FINDINGS.md recommendation 3 — "Re-point remaining effort at
/// `generate_possible_actions`... its ~75 allocations per action should be
/// attributed by call site before anything is changed — the
/// `RABUKA_TRACE_ALLOC_AT` backtrace tracer in `alloc_counter.rs` already does
/// exactly this and has never been used on this path." The tracer shipped
/// wired into `sim_bench` only; the same two public calls arm it around any
/// scope, so the per-op profile can now attribute without a release build.
///
/// The two modes matter because they are different code paths through the same
/// function: the test harness (and the web UI) run with `action_display` ON,
/// while every bot and `sim_bench` call `set_action_display(false)`
/// (`bot_arena.rs:2689`, `sim_bench.rs:912`). Display-only fields are gated on
/// that flag, so a single-mode figure attributes harness work to the engine.
///
/// A report, not a gate: its output is the input to the next catalogue batch.
#[test]
fn generate_possible_actions_call_site_attribution() {
    let _perf = perf_lock();
    use rabuka_engine::core::runtime_flags;

    let db = load_real_database();
    let mut g = representative_game(db.clone());

    // Warm the decode caches so load-time work is not attributed to the trace.
    let _ = g.state.player1.hand.cards.len();
    let _ = game_setup::generate_possible_actions(&g.state);

    let attribute = |label: &str| -> u64 {
        alloc_counter::arm_alloc_trace();
        let actions = game_setup::generate_possible_actions(&g.state);
        let sites = alloc_counter::disarm_alloc_trace();
        let total: u64 = sites.iter().map(|(_, n, _)| n).sum();
        println!(
            "\n=== CALL-SITE ATTRIBUTION: generate_possible_actions [{label}] ===\n\
             {total} allocations across {} distinct call sites ({} actions)\n",
            sites.len(),
            actions.len()
        );
        for (site, count, bytes) in sites.iter().take(12) {
            println!("{count:>6}x {bytes:>9}B  {site}");
        }
        assert!(
            !sites.is_empty(),
            "the tracer captured nothing in mode {label} — either the feature \
             is off or the engine no longer allocates in this path, and this \
             report would be vacuous"
        );
        total
    };

    let display_on = attribute("display ON — harness/web UI default");
    // A real bot run has BOTH flags off: `action_display` (bot_arena.rs:2689)
    // and ability debug (`ABILITY_DEBUG` defaults to false; only the test
    // harness and the web server's trace mode turn it on). Measuring with
    // debug still on was mislabelling ~13 verdict-string allocations as
    // "production".
    runtime_flags::set_action_display(false);
    rabuka_engine::ability::debug::set_debug(false);
    let production = attribute("production — display off AND debug off (bots)");
    rabuka_engine::ability::debug::set_debug(true);
    runtime_flags::set_action_display(true);

    println!(
        "\nproduction delta: {production} vs {display_on} with display on \
         ({} display-only allocations)\n",
        display_on.saturating_sub(production)
    );
    assert!(
        production <= 5,
        "production (display off, debug off) generate_possible_actions \
         allocated {production}; measured 2 (the pre-sized actions Vec and one \
         condition buffer). Anything more is a real allocation on the bot path."
    );

    // Execution is a SEPARATE path and this module has never measured it.
    // `sim_bench.rs:449` says "a single action makes ~300 allocations on this
    // workload" — that is `execute_action`, not generation. Attribute it on a
    // throwaway state so the next batch has a target list.
    let mut state = g.state.clone();
    let actions = game_setup::generate_possible_actions(&state);
    let pick = actions
        .iter()
        .find(|a| a.parameters.as_ref().is_some_and(|p| p.card_id.is_some()))
        .cloned();
    if let Some(action) = pick {
        runtime_flags::set_action_display(false);
        alloc_counter::arm_alloc_trace();
        let outcome = game_setup::execute_action(&mut state, &action);
        let sites = alloc_counter::disarm_alloc_trace();
        runtime_flags::set_action_display(true);

        let total: u64 = sites.iter().map(|(_, n, _)| n).sum();
        println!(
            "\n=== CALL-SITE ATTRIBUTION: execute_action ({} {:?}) ===\n\
             {total} allocations across {} distinct call sites\n",
            if outcome.is_ok() { "ok" } else { "err" },
            action.action_type,
            sites.len()
        );
        for (site, count, bytes) in sites.iter().take(15) {
            println!("{count:>6}x {bytes:>9}B  {site}");
        }
    }
}

/// Does the cost of one hand card depend on how many cards are in hand?
///
/// This is the §4.2 question turned into an assertion. Today
/// `calculate_play_cost_reduction` re-walks the stage ability set once per
/// hand card, so per-card cost grows with hand size even though the answer for
/// a given card does not. When §4.2 lands this test should invert.
///
/// Asserting the *current* behaviour on purpose: it is a tripwire. If it ever
/// fails, the quadratic got worse and the fix was undone. When §4.2 is
/// implemented, replace this with the opposite assertion.
/// The name-parts iterator must not allocate; the collecting form must.
///
/// This is the gate for the `card_name_parts` change. Three condition-path
/// call sites used to pay one `Vec` per card (`get_card_names`), and the
/// per-operation fixture does not exercise those sites, so nothing else here
/// would notice a regression that routes them back through the collecting
/// form. Pinning the mechanism directly costs two allocations to measure and
/// fails with a count, not a review comment.
#[test]
fn name_part_iteration_is_allocation_free() {
    let _perf = perf_lock();
    let db = load_real_database();
    let g = TestGame::new(db.clone());
    // LL-bp1-001-R+ prints three names: 上原歩夢&澁谷かのん&日野下花帆.
    let multi = g.id("LL-bp1-001-R+");

    let (iter_allocs, parts) = allocs_of(|| db.card_name_parts(multi).count());
    assert!(
        parts >= 3,
        "fixture must be a multi-name card, saw {parts} part(s)"
    );
    assert_eq!(
        iter_allocs, 0,
        "card_name_parts allocated {iter_allocs} time(s). It is the split \
         iterator itself and must be allocation-free — that is the whole \
         reason the condition path uses it instead of get_card_names."
    );

    let (vec_allocs, names) = allocs_of(|| db.get_card_names(multi));
    assert_eq!(names.len(), parts, "both forms must yield the same parts");
    assert!(
        vec_allocs >= 1,
        "get_card_names is the collecting form and must allocate the Vec; \
         seeing 0 means the two forms were conflated"
    );
}

/// A name-distinct condition evaluation must not allocate.
///
/// `max_distinct_names` is reached from every name-distinct condition check
/// (`location.rs` twice, `card_count.rs` once). It used to build a `HashMap`
/// for the name universe plus four `Vec`s (option masks, frontier, next,
/// kept); the SmallVec version allocates nothing on a stage-sized input
/// (3 cards × ≤3 names). This is the measurement for that change — the
/// per-operation fixture never evaluates a name-distinct condition.
#[test]
fn max_distinct_names_is_allocation_free_for_stage_sized_input() {
    let _perf = perf_lock();
    let db = load_real_database();
    let g = TestGame::new(db.clone());
    let multi = g.id("LL-bp1-001-R+"); // 3 names
    let single = g.id("PL!N-pb1-001-R"); // 1 name
    let sets: Vec<Vec<&str>> = vec![
        db.get_card_names(multi),
        db.get_card_names(single),
        db.get_card_names(multi),
    ];

    let (allocs, r) = allocs_of(|| rabuka_engine::ability::util::max_distinct_names(&sets));
    assert!(
        r.distinct >= 1,
        "expected a non-empty distinct count on the 3-card fixture, got {}",
        r.distinct
    );
    assert_eq!(
        allocs, 0,
        "max_distinct_names allocated {allocs} time(s) on a 3-card input. It \
         is the SmallVec version and must stay allocation-free at stage size — \
         a HashMap or Vec creeping back in shows up here."
    );
}

#[test]
fn cost_per_card_is_independent_of_hand_size() {
    let _perf = perf_lock();
    let db = load_real_database();
    let mut g = representative_game(db.clone());
    let probe = g.state.player1.hand.cards.first().copied();
    let Some(probe) = probe else { return };

    let cost_with_small_hand = {
        allocs_of(|| rabuka_engine::ability::util::compute_play_cost(&g.state, probe, &db)).0
    };

    // Fatten the hand substantially.
    let filler = g.id("PL!N-bp1-002-P");
    for _ in 0..10 {
        g.add_to_hand(filler);
    }
    let cost_with_big_hand = {
        allocs_of(|| rabuka_engine::ability::util::compute_play_cost(&g.state, probe, &db)).0
    };

    println!(
        "compute_play_cost for one card: {} allocs with a small hand, {} with \
         +10 cards  (a per-hand-card walk would inflate the second)",
        cost_with_small_hand, cost_with_big_hand
    );

    // Tripwire, not a target: a large inflation means the per-hand-card ability
    // walk is back or got worse.
    assert!(
        cost_with_big_hand <= cost_with_small_hand * 4 + 32,
        "cost for ONE hand card grew from {cost_with_small_hand} to \
         {cost_with_big_hand} when 10 unrelated cards were added. The answer for \
         a given card cannot depend on hand size, so something in the path is \
         iterating the hand. That is §4.2."
    );
}
