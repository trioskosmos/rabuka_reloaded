#![allow(dead_code, unused_imports)] // shared across test crates (run_all + extracted roots); usage varies per crate

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

mod assertions;
mod choices;
mod diagnostics;
mod trace;

#[macro_export]
macro_rules! assert_ability {
    ($game:expr, $player:expr, $cond:expr $(,)?) => {{
        if !($cond) {
            let __v = $crate::helpers::ability_verdicts(&mut $game, $player);
            panic!(
                "ability assertion failed: {}\n--- verdicts ---\n{}",
                stringify!($cond),
                __v
            );
        }
    }};
    ($game:expr, $player:expr, $cond:expr, $($arg:tt)+) => {{
        if !($cond) {
            let __v = $crate::helpers::ability_verdicts(&mut $game, $player);
            panic!(
                "{}\n--- verdicts ---\n{}",
                format!($($arg)+),
                __v
            );
        }
    }};
}

pub use choices::answer_choice;
pub use diagnostics::ability_verdicts;
pub(crate) use trace::canonical_lines;
pub(crate) use assert_ability;

use rabuka_engine::card::CardDatabase;
use rabuka_engine::card_loader::CardLoader;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::game_state::GameState;
use rabuka_engine::player::Player;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::types::{Phase, TurnPhase};
use rabuka_engine::zones::MemberArea;

// Under `compact_card_data` (the default) `load_cards_from_strs`
// ignores its argument and decodes the embedded blob, so embedding
// the 4 MB JSON here was pure lex/link weight on every test-crate
// compile. Only the non-compact (serde JSON) path needs the text.
#[cfg(not(feature = "compact_card_data"))]
static CARDS_JSON: &str = include_str!("../../../cards/cards.json");
#[cfg(feature = "compact_card_data")]
static CARDS_JSON: &str = "";

struct PreloadedDb {
    db: CardDatabase,
    pool: HashMap<i16, Vec<i16>>,
}

static PRELOADED: OnceLock<PreloadedDb> = OnceLock::new();

fn init_test_logger() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default()).try_init();
}

/// Milliseconds on the watchdog clock at the last observed test-helper
/// progress. The watchdog is an INACTIVITY timer: a slow but progressing test
/// binary keeps updating this and is never killed.
static LAST_PROGRESS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WATCHDOG_EPOCH: OnceLock<std::time::Instant> = OnceLock::new();

/// Record test progress for the watchdog. One relaxed atomic store; call it
/// from helper entry points, not from engine hot paths.
pub fn progress() {
    if let Some(epoch) = WATCHDOG_EPOCH.get() {
        LAST_PROGRESS_MS.store(
            epoch.elapsed().as_millis() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
}

fn start_test_watchdog() {
    static WATCHDOG: OnceLock<()> = OnceLock::new();
    WATCHDOG.get_or_init(|| {
        // An INACTIVITY budget, not a whole-binary budget: the old fixed
        // sleep from the first `load_real_database` killed a merely slow
        // run (debug build, single-threaded, slow CI runner) and diagnosed
        // it as a hang. Now the thread only fires when no helper has made
        // progress for `secs`, which is what "hung" actually means.
        let secs: u64 = std::env::var("RABUKA_TEST_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        let epoch = *WATCHDOG_EPOCH.get_or_init(std::time::Instant::now);
        progress();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let idle_ms = epoch.elapsed().as_millis() as u64
                - LAST_PROGRESS_MS.load(std::sync::atomic::Ordering::Relaxed);
            if idle_ms > secs.saturating_mul(1000) {
                eprintln!(
                    "\n!!! TEST WATCHDOG: no test-helper progress for {secs}s \
                     (RABUKA_TEST_TIMEOUT_SECS) — a test is hung; aborting the test binary !!!"
                );
                std::process::exit(101);
            }
        });
    });
}

pub fn load_real_database() -> Arc<CardDatabase> {
    init_test_logger();
    start_test_watchdog();
    PRELOADED.get_or_init(|| {
        let t0 = std::time::Instant::now();
        let cards =
            CardLoader::load_cards_from_strs(CARDS_JSON).expect("Failed to load embedded cards");
        let mut db = CardDatabase::load_or_create(cards);
        let tids: Vec<i16> = db.iter_cards().map(|(id, _)| id).collect();
        // Card ids are `i16`, and every distinct physical copy consumes one of
        // them just like a printed card does. The pool depth is therefore
        // DERIVED from the ids still free after the printed cards — never a
        // literal. It used to be a hard-coded 11, which was already close to
        // the ceiling (2700 cards * 12 ids = 32400 of 32767); adding BP08's
        // 172 cards pushed it to 34464 and `CardDatabase::create_copy` panicked
        // with "attempt to add with overflow" while preloading the shared DB,
        // taking down the whole suite. Now each expansion simply lowers the
        // per-card depth instead of overflowing, and `new_id`'s documented
        // aliasing fallback covers any test that needs more distinct instances
        // than the id space can give one card.
        let free_ids = (i16::MAX as usize).saturating_sub(tids.len());
        let copies_per_card = free_ids / tids.len();
        assert!(
            copies_per_card > 0,
            "card id space exhausted: {} printed cards leave no room for copy ids",
            tids.len()
        );
        let mut pool: HashMap<i16, Vec<i16>> = HashMap::new();
        for &tid in &tids {
            let mut v = Vec::with_capacity(copies_per_card);
            for _ in 0..copies_per_card {
                v.push(db.create_copy(tid));
            }
            pool.insert(tid, v);
        }
        let elapsed = t0.elapsed();
        eprintln!("[timing] db load: {}ms", elapsed.as_millis());
        PreloadedDb { db, pool }
    });
    static DB: OnceLock<Arc<CardDatabase>> = OnceLock::new();
    DB.get_or_init(|| Arc::new(PRELOADED.get().unwrap().db.clone()))
        .clone()
}

pub fn card_id(db: &CardDatabase, card_no: &str) -> i16 {
    // Fuzzy rarity fallback (`get_card_id`) is INTENTIONAL here: much of
    // the suite stages prints by base number or deliberately unrecognized
    // literals (type-filter characterization). An exact-print panic here
    // was tried in Batch D4 and broke 156 tests the same day — reverted.
    // Typo safety for CONFUSABLE prints comes from `assert_card_identity`
    // pins at the staging sites instead (TECH_DEBT T4).
    db.get_card_id(card_no)
        .unwrap_or_else(|| panic!("Card {card_no} not found in database"))
}

pub fn push_energy_zone_change(game: &mut TestGame, player: &str) {
    game.state
        .push_movement_event(-1, "energy_zone", "energy_deck", None, player, true);
}

pub fn fire_trigger(
    game: &mut TestGame,
    cid: i16,
    trigger: rabuka_engine::core::types::AbilityTrigger,
    trig: &str,
) {
    use rabuka_engine::core::types::AbilityTrigger as T;
    use rabuka_engine::triggers::TriggerKind;
    let (ab_idx, ability_id) = {
        let card = game.db.get_card(cid).unwrap();
        // Exact printed-trigger match first, then a trigger-MASK fallback:
        // combined printed strings ("登場/ライブ成功時") carry several triggers
        // in ONE ability, and the engine's own `ability_matches_trigger`
        // dispatches on the parsed mask, not the raw string — a helper that
        // only exact-matches can never fire those abilities (idx 679
        // LL-bp8-001-R＋ ab#0 was unreachable from tests for exactly this).
        let (idx, ab) = card
            .resolved_abilities()
            .enumerate()
            .find(|(_, a)| a.triggers.as_deref() == Some(trig))
            .or_else(|| {
                let kind = match trigger {
                    T::Activation => TriggerKind::Activation,
                    T::Debut => TriggerKind::Debut,
                    T::LiveStart => TriggerKind::LiveStart,
                    T::LiveSuccess => TriggerKind::LiveSuccess,
                    T::Constant => TriggerKind::Constant,
                    T::Auto => TriggerKind::Auto,
                };
                card.resolved_abilities()
                    .enumerate()
                    .find(|(_, a)| a.has_trigger(kind))
            })
            .unwrap_or_else(|| panic!("card {} lacks a '{trig}' ability", card.card_no));
        (idx, format!("{}_{}", card.card_no, ab.full_text))
    };
    let card_no = game.db.get_card(cid).unwrap().card_no.to_string();
    trace::emit_action(game, format!("A fire_idx {}@{} {}", card_no, cid, ab_idx));
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        trigger,
        pid.clone(),
        Some(card_no),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
    trace::dump_state(game, &game.trace);
}

/// Fire a card's `nth` ability that carries `trig`.
///
/// `nth` counts only the abilities whose trigger matches, so `nth = 0` is the
/// first one — which is what [`fire_trigger`] does. Both resolve the ability id
/// from the database (`card_no + "_" + full_text`) rather than hardcoding it, so
/// a test cannot go stale when the parser re-spaces an ability's text.
pub fn fire_trigger_nth(
    game: &mut TestGame,
    cid: i16,
    trigger: rabuka_engine::core::types::AbilityTrigger,
    trig: &str,
    nth: usize,
) {
    let (ab_idx, ability_id) = {
        let card = game.db.get_card(cid).unwrap();
        let (idx, ab) = card
            .resolved_abilities()
            .enumerate()
            .filter(|(_, a)| a.triggers.as_deref() == Some(trig))
            .nth(nth)
            .unwrap_or_else(|| panic!("card {} lacks '{trig}' ability #{nth}", card.card_no));
        (idx, format!("{}_{}", card.card_no, ab.full_text))
    };
    let card_no = game.db.get_card(cid).unwrap().card_no.to_string();
    trace::emit_action(game, format!("A fire_idx {}@{} {}", card_no, cid, ab_idx));
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        trigger,
        pid.clone(),
        Some(card_no),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
    trace::dump_state(game, &game.trace);
}

/// `fire_trigger` specialised for ライブ開始時 — by far the most common trigger
/// in the suite. 33 test files used to carry their own 22-line copy of this.
pub fn fire_live_start(game: &mut TestGame, cid: i16) {
    fire_trigger(
        game,
        cid,
        rabuka_engine::core::types::AbilityTrigger::LiveStart,
        "ライブ開始時",
    );
}

pub fn scan_autos_both(game: &mut TestGame) {
    if game.trace.live() {
        trace::emit_action(game, "A scan_autos_both".to_string());
    }
    game.trace.set_quiet(true);
    for pid in [
        game.state.player1.id.clone(),
        game.state.player2.id.clone(),
    ] {
        game.state.trigger_auto_abilities_for_player(&pid);
        game.state.process_pending_auto_abilities(&pid);
    }
    // The auto scan can raise an ordering or cost prompt. Answer it strictly:
    // only the kinds an auto scan legitimately produces, with a loud fallback
    // for anything else. A bare `if has_pending_choice() { answer(0) }` swallowed
    // misrouted prompts and was the last soft guard in the helper module.
    match game.state.get_pending_choice().cloned() {
        Some(rabuka_engine::ability::types::Choice::SelectAutoAbility { .. }) => {
            game.select_option(0);
        }
        Some(rabuka_engine::ability::types::Choice::SelectTarget { .. }) => {
            game.select_option(0);
        }
        Some(other) => panic!(
            "scan_autos_both: unexpected prompt after the auto scan: {other:?}"
        ),
        None => {}
    }
    game.drain_auto_ability_choices();
    game.trace.set_quiet(false);
    if game.trace.live() {
        trace::dump_state(game, &game.trace);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    P1,
    P2,
}

pub struct TestGame {
    pub db: Arc<CardDatabase>,
    pub state: GameState,
    debug_enabled: bool,
    pool_positions: RefCell<HashMap<i16, usize>>,
    trace: std::rc::Rc<trace::Trace>,
    #[cfg(feature = "alloc_tracker")]
    _alloc_guard: Option<rabuka_engine::alloc_counter::AllocGuard>,
}

impl TestGame {
    /// Fixed seed for the per-thread shuffle stream when Trace-v2 is active.
    ///
    /// Production play keeps the entropy-seeded stream (`rng.rs` C6: an
    /// unseeded thread seeds from OS entropy so shuffles are unpredictable).
    /// Trace mode is different: a trace is a differential-replay artifact, and
    /// Rust's entropy-seeded shuffle made shuffle-dependent traces flip between
    /// regenerations (measured v14b→v15: 2 PASS→DIVERGED flips, deck-order-only,
    /// after a live-result shuffle). Seeding the stream deterministically when
    /// `RABUKA_TRACE_DIR` is set makes every trace reproducible run-to-run
    /// WITHOUT touching engine behaviour outside trace mode. Tests that seed
    /// the RNG themselves still override this afterwards.
    const TRACE_RNG_SEED: u32 = 0x5EED_2026;

    pub fn new(db: Arc<CardDatabase>) -> Self {
        progress();
        let trace = trace::Trace::new();
        if trace.live() {
            rabuka_engine::rng::seed(Self::TRACE_RNG_SEED);
        }
        let mut p1 = Player::new("p1".into(), "Player 1".into(), true);
        let p2 = Player::new("p2".into(), "Player 2".into(), false);
        p1.is_first_attacker = true;

        let mut state = GameState::new(p1, p2, db);
        state.current_phase = Phase::Main;
        state.current_turn_phase = TurnPhase::FirstAttackerNormal;
        state.turn_number = 1;
        // The ability trace is a TEST ASSERTION SUBSTRATE, not a debug luxury:
        // tests search the trace for the ability/verdict they are asserting on
        // and report "not_found" without it. So it is always on.
        //
        // There used to be an `RABUKA_QUIET=1` switch here. It never worked:
        // it turned the trace off for 13 tests that read the trace, and the
        // `!quiet || RABUKA_DEBUG.is_ok()` guard left the debug-gated
        // `log::debug!` calls and the rule-log flush armed anyway, so it did not
        // even produce a quiet run. Removed rather than left as a trap. To get
        // a quiet full-suite run, leave RUST_LOG unset (see AGENTS.md).
        let debug_enabled = true;
        rabuka_engine::ability::debug::set_debug(true);

        let game = TestGame {
            db: state.card_database.clone(),
            state,
            debug_enabled,
            pool_positions: RefCell::new(HashMap::new()),
            trace,
            #[cfg(feature = "alloc_tracker")]
            _alloc_guard: rabuka_engine::alloc_counter::start(),
        };
        if game.trace.live() {
            let t = std::thread::current()
                .name()
                .unwrap_or("unknown")
                .to_string();
            game.trace.emit(format!("# test {}", t));
            game.trace.emit("V 2".to_string());
            trace::dump_state(&game, &game.trace);
        }
        game
    }

    fn consume_id(&self, card_no: &str, fallback: impl FnOnce(i16) -> i16) -> i16 {
        let template_id = card_id(&self.db, card_no);
        let pool = &PRELOADED.get().unwrap().pool;
        let mut positions = self.pool_positions.borrow_mut();
        let pos = positions.entry(template_id).or_insert(0);
        let id = pool
            .get(&template_id)
            .and_then(|v| v.get(*pos).copied())
            .unwrap_or_else(|| fallback(template_id));
        *pos += 1;
        /* A rust_id can be visible to the engine (recently_moved_cards,
           turn_movements, pending choice snapshots) without ever appearing in
           a zone @id token. Bind id -> card_no explicitly so the C replay
           can resolve those IDs instead of silently dropping the batch. */
        if self.trace.live() {
            self.trace.emit(format!("ID {} {}", id, card_no));
        }
        id
    }

    pub fn id(&self, card_no: &str) -> i16 {
        self.consume_id(card_no, |template_id| template_id)
    }

    pub fn new_id(&self, card_no: &str) -> i16 {
        progress();
        self.consume_id(card_no, |template_id| {
            // Past the id-space-derived copy pool: fall back to the shared
            // template id (same as id()). Always real card data, never a
            // collision — at the cost of aliasing: instances past the derived
            // depth are NOT distinct.
            // Bulk deck filler must use game.id() (shared template) anyway;
            // staged/played/tracked cards must stay within pool range.
            template_id
        })
    }

    pub fn id_ref(&self, card_no: &str) -> i16 {
        let template_id = card_id(&self.db, card_no);
        let pool = &PRELOADED.get().unwrap().pool;
        let positions = self.pool_positions.borrow();
        let pos = positions.get(&template_id).copied().unwrap_or(0);
        pool.get(&template_id)
            .and_then(|v| v.get(pos).copied())
            .unwrap_or(template_id)
    }

    pub fn set_active_side(&mut self, side: Side) {
        let (p1f, p2f) = match side {
            Side::P1 => (true, false),
            Side::P2 => (false, true),
        };
        self.state.player1.is_first_attacker = p1f;
        self.state.player2.is_first_attacker = p2f;
    }

    fn player_for(&mut self, side: Side) -> &mut Player {
        match side {
            Side::P1 => &mut self.state.player1,
            Side::P2 => &mut self.state.player2,
        }
    }

    pub fn add_to_hand_for(&mut self, side: Side, id: i16) {
        self.player_for(side).hand.cards.push(id);
    }

    pub fn give_energy_for(&mut self, side: Side, count: usize) {
        for _ in 0..count {
            let energy_card = self.id("LL-E-001-SD");
            // Insert at the active boundary so the positional convention
            // (prefix = active) holds even when waited energy exists.
            self.player_for(side).energy_zone.push_active(energy_card);
        }
    }

    pub fn try_play_to_stage_for(
        &mut self,
        side: Side,
        card_id: i16,
        area: MemberArea,
    ) -> Result<(), String> {
        self.set_active_side(side);
        let label = if self.trace.live() {
            Some(format!(
                "A play {} {} {}",
                card_id,
                area.to_index(),
                trace::active_seat(self)
            ))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::PlayMemberToStage,
            Some(card_id),
            Some(area),
            None,
        )
    }

    pub fn activate_ability_for(&mut self, side: Side, stage_card_id: i16) -> Result<(), String> {
        self.set_active_side(side);
        let label = if self.trace.live() {
            Some(format!(
                "A activate {} {}",
                stage_card_id,
                trace::active_seat(self)
            ))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::UseAbility,
            Some(stage_card_id),
            None,
            None,
        )
    }

    pub fn player(&mut self) -> &mut Player {
        &mut self.state.player1
    }

    pub fn add_to_hand(&mut self, id: i16) {
        self.add_to_hand_for(Side::P1, id);
    }

    pub fn add_to_discard(&mut self, id: i16) {
        self.state.player1.waitroom.cards.push(id);
    }

    pub fn add_to_stage(&mut self, area: MemberArea, id: i16) {
        self.state.player1.stage.set_area(area, id);
    }

    pub fn give_energy(&mut self, count: usize) {
        self.give_energy_for(Side::P1, count);
    }

    /// ONE runner for every main-phase test action: optional trace label,
    /// engine call (ability-indexed or plain), state dump. All the
    /// `play_*/activate_*/set_live_card/pass` wrappers below delegate here
    /// so the trace/dump discipline can't diverge between them.
    fn run_main_action(
        &mut self,
        trace_label: Option<String>,
        action: &ActionType,
        card_id: Option<i16>,
        area: Option<MemberArea>,
        ability_index: Option<usize>,
    ) -> Result<(), String> {
        if let Some(label) = trace_label {
            if self.trace.live() {
                trace::emit_action(self, label);
            }
        }
        let r = if let Some(idx) = ability_index {
            TurnEngine::execute_main_phase_action_with_ability_index(
                &mut self.state,
                action,
                card_id,
                None,
                None,
                None,
                Some(idx),
            )
        } else {
            // Pass `None` so occupied areas auto-detect baton touch (`play_to_stage_baton`);
            // explicit non-baton occupied plays use `play_to_stage_no_baton` (`Some(false)`).
            let flag = None;
            TurnEngine::execute_main_phase_action(
                &mut self.state,
                action,
                card_id,
                None,
                area,
                flag,
            )
        };
        trace::dump_state(self, &self.trace);
        if self.trace.live() {
            trace::emit_result(self, r.is_ok());
        }
        r
    }

    /// Play a member to a stage area.
    ///
    /// CAUTION: the stage has three slots, so a test that stages a member and then
    /// plays into the same area gets a BATON TOUCH — the occupant is replaced and
    /// sent to the waitroom. That is easy to do by accident and produces a *passing
    /// but wrong* test: a negative whose setup no longer holds the state it was
    /// written for. It happened in this suite, in `PL!-pb2-029-N`'s "stage is not
    /// all μ's" case, which passed vacuously because playing to centre baton-touched
    /// the very AZALEA member the test had staged.
    ///
    /// 137 tests were found to do this, so an assertion here was measured and
    /// reverted rather than landed unreviewed — see
    /// docs/PBLL02_ABILITY_REVIEW.md §8.3. Use `play_to_stage_baton` to say the
    /// overlap is intended.
    pub fn play_to_stage(&mut self, card_id: i16, area: MemberArea) {
        if let Some(occupant) = self.stage_occupant(card_id, area) {
            panic!(
                "BATON-TOUCH: play_to_stage into {area:?} already held {}. \
                 Use play_to_stage_baton if the swap is intended.",
                trace::ref_of(self, occupant)
            );
        }
        self.try_play_to_stage(card_id, area)
            .expect("play_to_stage failed");
    }

    /// Play a member into an area that may already be occupied, for tests that
    /// deliberately exercise a baton touch. Prefer `play_to_stage` everywhere else.
    pub fn play_to_stage_baton(&mut self, card_id: i16, area: MemberArea) {
        self.try_play_to_stage(card_id, area)
            .expect("play_to_stage_baton failed");
    }

    /// Play a member into an occupied area WITHOUT baton touch (Q336, Rule 9.6.2
    /// + 10.5.1): pays full cost, places the new member on stage, and sends the
    /// old occupant to the waitroom by rule action with no transient empty slot.
    pub fn play_to_stage_no_baton(&mut self, card_id: i16, area: MemberArea) {
        if self.trace.live() {
            let label = format!(
                "A play_nb {} {} {}",
                card_id,
                area.to_index(),
                trace::active_seat(self)
            );
            trace::emit_action(self, label);
        }
        let r = TurnEngine::execute_main_phase_action(
            &mut self.state,
            &ActionType::PlayMemberToStage,
            Some(card_id),
            None,
            Some(area),
            Some(false),
        );
        trace::dump_state(self, &self.trace);
        if self.trace.live() {
            trace::emit_result(self, r.is_ok());
        }
        r.expect("play_to_stage_no_baton failed");
    }

    /// Play a member as a TWO-member baton touch, replacing the members in `area_a` and
    /// `area_b` and landing in `land_in`.
    ///
    /// The engine takes the double-baton route only when the action carries two area
    /// INDICES (`card_indices`); with one index, or none, it takes the single-play path
    /// and a "baton touch" against an empty area just places the card. That is why
    /// `play_to_stage_baton` pointed at an empty slot cannot build the two-member debut
    /// that `PL!-pb2-000-DUO` is gated on — the gate needs `trigger_event.min_count = 2`
    /// recorded touches, and only this path records two.
    pub fn play_to_stage_double_baton(
        &mut self,
        card_id: i16,
        area_a: MemberArea,
        area_b: MemberArea,
        land_in: MemberArea,
    ) {
        let indices = vec![area_a.to_index(), area_b.to_index()];
        if self.trace.live() {
            let label = format!(
                "A play_double {} {} {} {} {}",
                card_id,
                area_a.to_index(),
                area_b.to_index(),
                land_in.to_index(),
                trace::active_seat(self)
            );
            trace::emit_action(self, label);
        }
        let r = TurnEngine::execute_main_phase_action(
            &mut self.state,
            &ActionType::PlayMemberToStage,
            Some(card_id),
            Some(indices.into()),
            Some(land_in),
            Some(false),
        );
        trace::dump_state(self, &self.trace);
        if self.trace.live() {
            trace::emit_result(self, r.is_ok());
        }
        r.expect("play_to_stage_double_baton failed");
    }

    /// The card currently in `area` of OUR stage, if it is not the card being played.
    /// Lets a test assert its own setup, which is what would have caught §8.3's
    /// vacuous negative.
    pub fn stage_occupant(&self, card_id: i16, area: MemberArea) -> Option<i16> {
        let idx = area.to_index();
        let slot = *self.state.player1.stage.stage.get(idx)?;
        (slot != -1 && slot != card_id).then_some(slot)
    }

    pub fn try_play_to_stage(&mut self, card_id: i16, area: MemberArea) -> Result<(), String> {
        // Gated on `trace.live()`: `run_main_action` only emits when
        // tracing, and `ref_of` scans every zone — building the label
        // unconditionally was pure waste on normal runs.
        let label = if self.trace.live() {
            Some(format!(
                "A play {} {} {}",
                card_id,
                area.to_index(),
                trace::active_seat(self)
            ))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::PlayMemberToStage,
            Some(card_id),
            Some(area),
            None,
        )
    }

    pub fn activate_ability(&mut self, stage_card_id: i16) {
        self.try_activate_ability(stage_card_id)
            .expect("activate_ability failed");
    }

    pub fn try_activate_ability(&mut self, stage_card_id: i16) -> Result<(), String> {
        let label = if self.trace.live() {
            Some(format!(
                "A activate {} {}",
                stage_card_id,
                trace::active_seat(self)
            ))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::UseAbility,
            Some(stage_card_id),
            None,
            None,
        )
    }

    pub fn activate_ability_index(&mut self, stage_card_id: i16, ability_index: usize) {
        self.try_activate_ability_index(stage_card_id, ability_index)
            .expect("activate_ability_index failed");
    }

    pub fn try_activate_ability_index(
        &mut self,
        stage_card_id: i16,
        ability_index: usize,
    ) -> Result<(), String> {
        let label = if self.trace.live() {
            Some(format!(
                "A activate_idx {} {} {}",
                stage_card_id,
                ability_index,
                trace::active_seat(self)
            ))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::UseAbility,
            Some(stage_card_id),
            None,
            Some(ability_index),
        )
    }

    pub fn set_live_card(&mut self, card_id: i16) {
        let label = if self.trace.live() {
            Some(format!("A setlive {} {}", card_id, trace::active_seat(self)))
        } else {
            None
        };
        self.run_main_action(
            label,
            &ActionType::SetLiveCard,
            Some(card_id),
            None,
            None,
        )
        .expect("set_live_card failed");
    }

    pub fn pass(&mut self) {
        let label = format!("A pass {}", trace::active_seat(self));
        self.run_main_action(Some(label), &ActionType::Pass, None, None, None)
            .expect("pass failed");
    }

    /// One step of the old fail-open `pass()` idiom: when a prompt is pending,
    /// `pass()` used to resume the pending choice with an empty answer (decline
    /// a skippable prompt, default to option 0 for a mandatory one) instead of
    /// advancing the phase. §4.6 made mandatory prompts reject that empty
    /// answer, so walk loops that implicitly answered prompts through `pass()`
    /// call this instead: answer the pending prompt exactly the way the empty
    /// answer used to resolve (one prompt per call, never advancing the phase),
    /// otherwise pass.
    pub fn pass_or_answer(&mut self) {
        match self.state.get_pending_choice().cloned() {
            Some(choice) if choice.allow_skip() => self.select_indices(&[]),
            Some(
                rabuka_engine::ability::types::Choice::SelectHeartColor { .. }
                | rabuka_engine::ability::types::Choice::SelectHeartType { .. }
                | rabuka_engine::ability::types::Choice::SelectAutoAbility { .. }
                | rabuka_engine::ability::types::Choice::SelectLiveSuccess { .. },
            ) => self.select_option(0),
            // Non-skippable SelectCard/SelectTarget/SelectPosition already
            // rejected the old empty answer; keep the loud failure.
            _ => self.pass(),
        }
    }

    /// Step the turn until `target` is the current phase.
    ///
    /// Prefer this over `for _ in 0..3 { game.pass() }`. A blind count works
    /// only while the phase sequence is frozen: the moment a phase gains or
    /// loses a step, the test is standing in a different window than it thinks,
    /// and the first thing that "breaks" is the test's own setup rather than the
    /// engine. Panics instead of spinning when the phase is never reached.
    ///
    /// Targets worth knowing (each established by driving a real live):
    ///   * `LiveCardSetFirstAttacker` / `LiveCardSetSecondAttacker` — where
    ///     `set_live_card` belongs, for the first and second attacker.
    ///   * `FirstAttackerPerformance` — where ライブ開始時 is scanned.
    ///   * `SecondAttackerPerformance` — where the YELL happens; the yell prompt
    ///     does not exist yet in the first attacker's phase, so a test waiting for
    ///     a SelectAutoAbility from a yell must step to this one or later.
    ///   * `LiveVictoryDetermination` — after both performances, with the
    ///     snapshots recorded.
    ///   * `Active` — one full turn later; the reliable way to be sure EVERY
    ///     live phase was traversed when the thing under test is ライブ成功時,
    ///     which resolves as the live closes. `LiveVictoryDetermination` is too
    ///     early for it.
    pub fn advance_to_phase(&mut self, target: rabuka_engine::game_state::Phase) {
        for _ in 0..16 {
            if self.state.current_phase == target {
                return;
            }
            // §4.6: a prompt left pending by the caller's previous action (e.g.
            // a yell auto-ability raised by the pass that entered the current
            // phase) used to be answered by the empty `pass()` below. Answer it
            // first — one prompt per iteration — then keep stepping.
            if self.has_pending_choice() {
                self.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
                answer_choice(self, 0);
                continue;
            }
            self.pass();
            if self.state.current_phase == target {
                // Arrived: hand any prompt raised by this step to the CALLER.
                // The phase you are stepping into is often the one whose window
                // raises the prompt (a ライブ開始時 position change, say), and
                // draining it here would consume the very choice the test came
                // to inspect. An empty answer is not an option either — a
                // non-skippable prompt rejects it.
                return;
            }
            while self.has_pending_choice() {
        self.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
                answer_choice(self, 0);
            }
        }
        panic!(
            "the turn never reached {:?} within 16 passes (stuck at {:?})",
            target, self.state.current_phase
        );
    }
}

pub fn fill_decks(game: &mut TestGame, filler: i16) {
    fill_decks_n(game, filler, 30);
}

/// Clear both main decks, then put `n` copies of `filler` in each (T5:
/// count-parameterised form of the hoisted local `fill_decks` variants).
pub fn fill_decks_n(game: &mut TestGame, filler: i16, n: usize) {
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..n {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
}

/// The suite's most common deck setup: 40 copies of the standard filler in
/// each main deck. Hoisted from 11 identical local `fill_decks(game)` helpers.
pub fn fill_decks_default(game: &mut TestGame) {
    fill_decks_default_n(game, 40);
}

/// [`fill_decks_n`] with the standard filler (`PL!-sd1-010-SD`, shared id).
pub fn fill_decks_default_n(game: &mut TestGame, n: usize) {
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks_n(game, filler, n);
}

/// Append `n` copies of `filler` to each main deck WITHOUT clearing (the
/// pre-T5 local variants relied on the decks' current contents, e.g.
/// staged deck-top cards staying under the filler).
pub fn append_decks_n(game: &mut TestGame, filler: i16, n: usize) {
    for _ in 0..n {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
}

/// [`append_decks_n`] with the standard filler (shared id).
pub fn append_decks_default_n(game: &mut TestGame, n: usize) {
    let filler = game.id("PL!-sd1-010-SD");
    append_decks_n(game, filler, n);
}

/// Append `n` FRESH instances (one `new_id` per push, both decks) without
/// clearing — for tests that need distinct filler instances per slot.
pub fn append_decks_new_ids_n(game: &mut TestGame, card_no: &str, n: usize) {
    for _ in 0..n {
        let f = game.new_id(card_no);
        game.state.player1.main_deck.cards.push(f);
        let f = game.new_id(card_no);
        game.state.player2.main_deck.cards.push(f);
    }
}

pub fn put_on_deck_top(game: &mut TestGame, player: u8, card: i16) {
    game.state.seat_player_mut(player).main_deck.cards.insert(0, card);
}

pub fn fill_energy_deck(game: &mut TestGame, player: u8, count: usize) {
    let db = game.db.clone();
    let deck = &mut game.state.seat_player_mut(player).energy_deck;
    let energy = card_id(&db, "LL-E-001-SD");
    for _ in 0..count {
        deck.cards.push(energy);
    }
}
