use crate::constants::MAX_LIVE_CARDS;
use crate::game_state::{GameState, Phase};
use crate::zones::ResolutionZone;
use crate::types::LogEntry;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
use smallvec::SmallVec;

/// Replay-only performance park stage: 0 = off (native), 1 = park
/// after the 8.3.14 yell auto-scan, 2 = additionally park after
/// re-yell+reconcile (before `check_live_success` drains). Lets
/// differential replay step in PHP resim order (yell -> drain ->
/// success per performer). Never set in native play; the bridge
/// replay sets it for the duration of one replay_rust call.
///
/// `AtomicU8` does not exist at all on targets without atomics (thumbv4t,
/// i.e. the GBA), where this static failed to compile. Those ports are
/// single-threaded and never run the PHP replay bridge, so a plain cell with
/// the same store/load surface is exactly equivalent there.
#[cfg(target_has_atomic = "8")]
static REPLAY_PARK_PERFORMANCE: core::sync::atomic::AtomicU8 =
    core::sync::atomic::AtomicU8::new(0);

#[cfg(not(target_has_atomic = "8"))]
struct ReplayPark(core::cell::UnsafeCell<u8>);

#[cfg(not(target_has_atomic = "8"))]
// SAFETY: only reachable on single-threaded targets, which have no atomics to
// begin with; there is no second thread that could race this cell.
unsafe impl Sync for ReplayPark {}

#[cfg(not(target_has_atomic = "8"))]
impl ReplayPark {
    fn store(&self, v: u8, _order: core::sync::atomic::Ordering) {
        unsafe { *self.0.get() = v }
    }
    fn load(&self, _order: core::sync::atomic::Ordering) -> u8 {
        unsafe { *self.0.get() }
    }
}

#[cfg(not(target_has_atomic = "8"))]
static REPLAY_PARK_PERFORMANCE: ReplayPark = ReplayPark(core::cell::UnsafeCell::new(0));
#[cfg(feature = "3ds")]
extern "C" {
    fn _3ds_tdbg(msg: *const u8);
}

#[cfg(feature = "3ds")]
macro_rules! tdbg {
    ($($arg:tt)*) => {{
        let msg = format!($($arg)*);
        let s = format!("{}\0", msg);
        unsafe { _3ds_tdbg(s.as_ptr()); }
    }};
}
#[cfg(not(feature = "3ds"))]
macro_rules! tdbg {
    ($($arg:tt)*) => {};
}

/// What a play-time cost reduction asks the player to PAY.
///
/// The corpus has two shapes and they pay differently, so the hook branches
/// on the plan instead of assuming one payment:
/// * `ShuffleWaitroom` — 「自分の控え室にあるすべてのメンバーカードを
///   シャッフルし、デッキの下に置いてもよい」 (`PL!N-bp7-011`);
/// * `WaitStage` — 「自分のステージにいる名前の異なる『Printemps』の
///   メンバーを2人ウェイトにしてもよい」 (`PL!-pb2-012`).
///
/// Before this existed the reduction was not merely unreachable, it was
/// **unearnable**: `is_play_time_cost` kept it out of the constant pass and
/// nothing else ever applied it (docs/FINDINGS.md PLT).
#[derive(Debug, Clone)]
enum PlayTimeReduction {
    ShuffleWaitroom { amount: i8 },
    WaitStage {
        amount: i8,
        count: u8,
        distinct_name: bool,
        group: Option<String>,
    },
}

/// Performance state restored from a Rule 8.3.14 pause or freshly built by
/// Phase A (yell), handed to the heart check. Field-for-field the paused
/// `PendingPerformance` snapshot.
struct PerfSetup {
    performer_id: String,
    drained: bool,
    turn: u8,
    nhm_flat: Vec<(
        i16,
        crate::card::HeartColor,
        crate::core::game_modifiers::ModifierEntry,
    )>,
    yell_data: crate::types::LivePerformanceData,
    resolution_zone: ResolutionZone,
}

impl super::TurnEngine {
    /// Flatten the (card, colour) need-heart modifier table into one sorted
    /// list. Both levels are `HashMap`s, so the raw iteration order is
    /// arbitrary; the consumer dedups `(card_id, color)` first-wins and
    /// resolves conflicting `set` values the same way, so sorting makes the
    /// survivor a function of the card data, not iterator order.
    fn flatten_need_heart_modifiers(
        game_state: &GameState,
    ) -> Vec<(
        i16,
        crate::card::HeartColor,
        crate::core::game_modifiers::ModifierEntry,
    )> {
        let mut nhm_flat: Vec<(
            i16,
            crate::card::HeartColor,
            crate::core::game_modifiers::ModifierEntry,
        )> = game_state
            .mods
            .need_heart_modifiers
            .iter()
            .flat_map(|(&card_id, colors)| {
                colors
                    .iter()
                    .map(move |(&color, entry)| (card_id, color, *entry))
            })
            .collect();
        nhm_flat.sort_by_key(|(card_id, color, _)| (*card_id, color.index(), color.as_str()));
        nhm_flat
    }

    /// Snapshot the initial yell reveals (and their owners, E9) BEFORE auto
    /// abilities fire, since re-yell abilities may discard them (clearing
    /// `revealed_cards`). No-op when a snapshot already exists.
    fn snapshot_initial_yell_reveals(game_state: &mut GameState) {
        if game_state.initial_yell_revealed_cards.is_empty() {
            game_state.initial_yell_revealed_cards = game_state.revealed_cards.clone();
            // E9: snapshot owners alongside (meta is index-aligned;
            // pad defensively if a legacy path pushed without meta).
            let mut owners: SmallVec<[Option<u8>; 8]> = game_state
                .revealed_card_meta
                .iter()
                .map(|m| m.owner)
                .collect();
            if owners.len() != game_state.initial_yell_revealed_cards.len() {
                log::debug!(
                    "[YELL_SNAPSHOT] owner meta len={} != revealed len={}; padding/truncating",
                    owners.len(),
                    game_state.initial_yell_revealed_cards.len()
                );
                owners.resize(game_state.initial_yell_revealed_cards.len(), None);
            }
            game_state.initial_yell_revealed_card_owners = owners;
        }
    }

    /// Apply any re-yell (replace) or additional yell (append) tallies stashed
    /// by `execute_perform_yell` during the 8.3.14 window (rules 8.3.13.1 /
    /// 8.3.14). A rebuild recorded for ANOTHER performer is put back.
    fn apply_pending_reyell_rebuild(
        game_state: &mut GameState,
        performer_id: &str,
        yell_data: &mut crate::types::LivePerformanceData,
    ) {
        let rebuild_for_this_performer = game_state
            .pending_reyell_rebuild
            .as_ref()
            .is_some_and(|rb| rb.owner == performer_id);
        if let Some(rebuilt) = game_state.pending_reyell_rebuild.take() {
            if !rebuild_for_this_performer {
                game_state.pending_reyell_rebuild = Some(rebuilt);
            } else {
                log::debug!(
                    "[REYELL_APPLY] performer={} replace={} n={} cards={:?} note_icons={}",
                    performer_id,
                    rebuilt.replace,
                    rebuilt.yell_cards.len(),
                    rebuilt
                        .yell_cards
                        .iter()
                        .map(|yc| yc.card_no.to_string())
                        .collect::<Vec<_>>(),
                    rebuilt.note_icons
                );
                if rebuilt.replace {
                    // Full re-yell: only the re-yelled cards participate.
                    yell_data.yell_cards = rebuilt.yell_cards;
                    yell_data.note_icons = rebuilt.note_icons;
                } else {
                    // Additional N-card yell: append onto the initial yell.
                    yell_data.yell_cards.extend(rebuilt.yell_cards);
                    yell_data.note_icons =
                        yell_data.note_icons.saturating_add(rebuilt.note_icons);
                }
                // Recompute total_hearts = stage_hearts + all surviving yell blade_hearts
                // so stage hearts are never wiped out of snap.total_hearts.
                let stage_hearts = {
                    let p = if performer_id == game_state.player1.id {
                        &game_state.player1
                    } else {
                        &game_state.player2
                    };
                    p.calculate_stage_hearts(
                        &game_state.card_database,
                        &game_state.mods.heart_color_multiplier,
                        &game_state.mods.heart_override,
                        &game_state.mods.heart_modifiers,
                        &game_state.mods.heart_copy,
                    )
                };
                let mut combined = [0u8; 8];
                for (color, count) in &stage_hearts.hearts {
                    let idx = color.index();
                    if idx < 8 {
                        combined[idx] = combined[idx].saturating_add(*count);
                    }
                }
                for yc in &yell_data.yell_cards {
                    for i in 0..8 {
                        combined[i] = combined[i].saturating_add(yc.blade_hearts[i]);
                    }
                }
                yell_data.total_hearts = combined;
                game_state.set_cheer_count_by_id(performer_id, yell_data.note_icons);
                game_state.re_yell_occurred = false;
            }
        }
    }

    /// Enrich member contributions / breakdown / triggered abilities from the
    /// recorded ability applications (review-capture mode only; otherwise the
    /// application ledgers are cleared). Draw-effect and constant-score
    /// sources are folded in here as well.
    #[allow(clippy::too_many_arguments)]
    fn enrich_performance_snapshot(
        game_state: &mut GameState,
        is_first: bool,
        perf_player_id: &str,
        draw_effects_occurred: bool,
        mc: &mut Vec<crate::types::MemberContribution>,
        bd: &mut crate::types::Breakdown,
        tas: &mut Vec<crate::types::TriggeredAbility>,
    ) {
        if crate::core::runtime_flags::review_capture_enabled() {
            let all_apps = core::mem::take(&mut game_state.ability_applications);
            let mut apps = Vec::new();
            let mut other_apps = Vec::new();
            let mut considered = Vec::new();
            let mut other_considered = Vec::new();
            {
                let p = if perf_player_id == game_state.player1.id {
                    &game_state.player1
                } else {
                    &game_state.player2
                };
                let performer_owns = |cid: i16| -> bool {
                    p.stage.stage.contains(&cid)
                        || p.live_card_zone.cards.contains(&cid)
                        || p.success_live_card_zone.cards.contains(&cid)
                };
                for app in all_apps {
                    let belongs = (app.target_card_id != -1 && performer_owns(app.target_card_id))
                        || (app.source_card_id != -1 && performer_owns(app.source_card_id));
                    if belongs {
                        apps.push(app);
                    } else {
                        other_apps.push(app);
                    }
                }
                game_state.ability_applications = other_apps.into();
                let all_considered = core::mem::take(&mut game_state.considered_abilities);
                for c in all_considered {
                    if c.source_card_id != -1 && performer_owns(c.source_card_id) {
                        considered.push(c);
                    } else {
                        other_considered.push(c);
                    }
                }
                game_state.considered_abilities = other_considered.into();
            }
            crate::turn::live::enrich_from_applications(
                mc,
                bd,
                tas,
                &apps,
                &considered,
                &game_state.card_database,
            );

            // Also collect draw effect triggered ability
            if draw_effects_occurred {
                tas.push(crate::types::TriggeredAbility {
                    source_card_id: -1,
                    name: "Draw Effect".to_string(),
                    card_name: crate::types::ArcStr::default(),
                    effect_text: "カードを引く効果が発動しました".to_string().into(),
                    condition_text: None,
                    condition_passed: None,
                    applied: true,
                    is_public: true,
                });
            }

            // Add constant score source info into breakdown.scores
            let stage_cards = if is_first {
                &game_state.first_attacker().stage.stage
            } else {
                &game_state.second_attacker().stage.stage
            };
            for (cid, text, val) in &game_state.mods.constant_score_sources {
                if stage_cards.contains(cid) {
                    bd.scores.push(crate::types::ScoreLine {
                        source: text.clone(),
                        value: u8::try_from(val.unsigned_abs()).unwrap_or(0),
                    });
                }
            }
        } else {
            game_state.ability_applications.clear();
            game_state.considered_abilities.clear();
        }
    }

    /// Post-snapshot auto scans: the performer's own autos, then the
    /// opponent's (e.g. "when opponent performs a live"), repeated when draw
    /// effects occurred.
    fn scan_post_snapshot_autos(
        game_state: &mut GameState,
        pid: &str,
        draw_effects_occurred: bool,
    ) {
        Self::trigger_auto_abilities_for_player(game_state, pid);
        game_state.process_pending_auto_abilities(pid);
        // Fail-closed opponent scan: an unresolvable `pid` skips only the
        // opponent blocks below (the performer's own scans above and in
        // the draw repeat still run); it never defaults to player1.
        let opponent_id = game_state.try_opponent_id(pid);
        if opponent_id.is_none() {
            log::error!(
                "[SCAN_POST_SNAPSHOT] unresolvable performer '{}' — skipping opponent auto scan (wrong-player guard)",
                pid
            );
        }
        if let Some(opponent_id) = &opponent_id {
            Self::trigger_auto_abilities_for_player(game_state, opponent_id);
            game_state.process_pending_auto_abilities(opponent_id);
        }
        if draw_effects_occurred {
            Self::trigger_auto_abilities_for_player(game_state, pid);
            game_state.process_pending_auto_abilities(pid);
            if let Some(opponent_id) = &opponent_id {
                Self::trigger_auto_abilities_for_player(game_state, opponent_id);
                game_state.process_pending_auto_abilities(opponent_id);
            }
        }
    }

    /// Log a phase transition to both rule_log and structured_log.
    /// Uses [[key]] translatable markers for bilingual frontend rendering.
    /// No-op under the `headless` feature (bot playouts never render these).
    #[cfg(not(feature = "headless"))]
    fn log_phase(game_state: &mut GameState, marker_key: &str) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        let text = format!("[[{}]]", marker_key);
        game_state.push_debug_note_fmt(format_args!("phase {}", marker_key));
        game_state.push_rule_log(text.clone());
        game_state.push_structured_log(LogEntry {
            text,
            turn: game_state.turn_number,
            player_label: "SYSTEM".into(),
            source_card_id: None,
            source_card_name: None,
            category: "phase_transition".to_string(),
            metadata: None,
        });
    }

    #[cfg(feature = "headless")]
    fn log_phase(_game_state: &mut GameState, _marker_key: &str) {}

    /// Log the start of a new turn.
    /// Uses [[turn_start:turn=N]] translatable marker.
    fn log_turn_start(game_state: &mut GameState) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        let text = format!("[[turn_start:turn={}]]", game_state.turn_number);
        game_state.push_rule_log(text.clone());
        game_state.push_structured_log(LogEntry {
            text,
            turn: game_state.turn_number,
            player_label: "SYSTEM".into(),
            source_card_id: None,
            source_card_name: None,
            category: "turn_transition".to_string(),
            metadata: Some(crate::core::types::LogMetadata::TurnStart {
                turn: game_state.turn_number,
            }),
        });
    }

    pub fn advance_phase(game_state: &mut GameState) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            game_state,
            "advance_phase",
            None,
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("advance_phase");
        debug_assert!(
            game_state.phase_invariant(),
            "Phase invariant violated before advance_phase"
        );

        if matches!(
            game_state.current_phase,
            Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
        ) {
            return;
        }

        if game_state.current_turn_phase == crate::game_state::TurnPhase::FirstAttackerNormal
            || game_state.current_turn_phase == crate::game_state::TurnPhase::SecondAttackerNormal
        {
            match game_state.current_phase {
                Phase::Active => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::active");
                    tdbg!("PHASE_ACTIVE:0");
                    game_state.reset_keyword_tracking();
                    tdbg!("PHASE_ACTIVE:1 reset_keyword_tracking OK");
                    // recalculate_constants skipped — check_timing at the end of
                    // this block calls it internally.
                    // Q135: Weighed members become active during the active phase (7.4.1).
                    // Rule 7.4.1: Only the turn player activates their wait cards.
                    // Q180: "cannot_activate_by_effect" restrictions (e.g. PL!-pb1-009-R 矢澤にこ
                    // ab#1) only block effect-based activation, not the natural Active phase
                    // rule. Therefore cannot_activate_members is NOT checked here.
                    // Per-card constant_cannot_activate_members (e.g. "このメンバーはアクティブ
                    // フェイズにアクティブにしない") still applies.
                    let turn_player = game_state.active_player();
                    // Per-card `constant_cannot_activate_members`,
                    // parsed once for the phase: player-level
                    // entries ("p1"/"p2") fail the parse and never
                    // match a card id, so filtering them out up
                    // front is equivalent to the per-card
                    // `parse::<i16>() == Ok(cid)` test this
                    // replaces (catalogue §4.9). Nothing in the
                    // block mutates the list, so the parse is
                    // loop-invariant.
                    let constant_blocked: SmallVec<[i16; 8]> = game_state
                        .constant_cannot_activate_members
                        .iter()
                        .filter_map(|x| x.parse::<i16>().ok())
                        .collect();
                    // The stage is exactly 3 slots, so the wait-activate
                    // set never exceeds 3 ids: a `SmallVec` keeps it on
                    // the stack and the Active phase (run twice per turn)
                    // allocates nothing here.
                    let to_activate: SmallVec<[i16; 3]> = turn_player
                        .stage
                        .stage
                        .iter()
                        .filter_map(|&cid| {
                            if cid == -1 {
                                return None;
                            }
                            if game_state.mods.get_orientation_modifier(cid) != Some("wait") {
                                return None;
                            }
                            // Skip members with a constant cannot_activate restriction
                            // (per-card, e.g. "このメンバーはアクティブフェイズにアクティブにしない")
                            if constant_blocked.contains(&cid) {
                                return None;
                            }
                            // Skip members with an active delayed_cannot_active flag
                            if game_state.mods.is_delayed_cannot_active(cid) {
                                return None;
                            }
                            Some(cid)
                        })
                        .collect();
                    tdbg!("PHASE_ACTIVE:3 wait_activate {} cards", to_activate.len());
                    // Q280: capture per-card flags for THIS turn player's own cards and
                    // which energy cards must stay inactive, BEFORE the mutable phase work
                    // below so `turn_player`'s immutable borrow does not span them.
                    let active_energy = turn_player.energy_zone.active_count() as usize;
                    let excluded_energy = turn_player
                        .energy_zone
                        .cards
                        .iter()
                        .enumerate()
                        .filter(|(index, &card_id)| {
                            *index >= active_energy
                                && game_state.mods.is_delayed_cannot_active(card_id)
                        })
                        .count();
                    log::debug!(
                        "[ACTIVE_ENERGY] total={} active_before={} excluded_waited_restricted={}",
                        turn_player.energy_zone.cards.len(),
                        active_energy,
                        excluded_energy
                    );
                    // §4.9: `all_card_ids` already returns a
                    // `SmallVec`; the previous `HashSet` collect
                    // allocated and hashed ~15 ids only to feed a
                    // membership test that a slice scan serves.
                    //
                    // `owned` is read only by
                    // `tick_delayed_cannot_active_for`, whose
                    // `delayed_cannot_active` map is empty on the
                    // common path (the flag is set by a handful of
                    // abilities). A 60-card main deck + 12 energy +
                    // hand + stage already exceeds the
                    // `SmallVec<[i16; 64]>` inline capacity, so
                    // building the full owned set spills a ~256 B
                    // buffer to the heap every Active phase for a
                    // scan that runs zero times. Build it only when
                    // there is a flag to tick; the empty `SmallVec`
                    // stays inline and the retain over an empty map
                    // is a no-op either way.
                    let owned = if game_state.mods.delayed_cannot_active.is_empty() {
                        SmallVec::new()
                    } else {
                        turn_player.all_card_ids()
                    };
                    for &cid in &to_activate {
                        game_state.mods.add_orientation_modifier(cid, "active");
                    }
                    tdbg!("PHASE_ACTIVE:4 wait activated");
                    // Q280: tick delayed cannot-active flags for THIS turn player's own
                    // cards only. An opponent's intervening active phase must NOT clear
                    // a "次のターンのアクティブフェイズにアクティブしない" flag.
                    game_state.mods.tick_delayed_cannot_active_for(&owned);
                    game_state
                        .active_player_mut()
                        .activate_all_energy_exclude(excluded_energy);
                    tdbg!("PHASE_ACTIVE:6 activate_all_energy OK");
                    // Orientation + energy activation changed → constant outputs stale.
                    Self::check_timing(game_state);
                    tdbg!("PHASE_ACTIVE:7 check_timing OK");
                    Self::log_phase(game_state, "phase_energy");
                    tdbg!("PHASE_ACTIVE:8 log_phase OK");
                    game_state.current_phase = Phase::Energy;
                    tdbg!("PHASE_ACTIVE:DONE");
                }
                Phase::Energy => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::energy");
                    tdbg!("PHASE_ENERGY:0");
                    let _drawn_card = game_state.active_player_mut().draw_energy();
                    // check_timing removed: redundant with the Draw-phase call that
                    // immediately follows (only log_phase sits between them); the
                    // full suite passes without it.
                    Self::log_phase(game_state, "phase_draw");
                    game_state.current_phase = Phase::Draw;
                }
                Phase::Draw => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::draw");
                    let _drawn = game_state.active_player_mut().draw_card();
                    // recalculate_constants skipped — check_timing below calls it
                    Self::check_timing(game_state);
                    Self::log_phase(game_state, "phase_main");
                    game_state.current_phase = Phase::Main;
                }
                Phase::Main => {
                    tdbg!("PHASE_MAIN:0");
                    // check_timing removed: the Draw-phase call directly above already
                    // ran with identical state (nothing mutates between); full suite passes.
                    if game_state.current_turn_phase
                        == crate::game_state::TurnPhase::FirstAttackerNormal
                    {
                        Self::log_phase(game_state, "phase_active_second");
                        // Drop momentary P1 Main-phase reveals before P2's turn
                        // begins so P2's reveal-and-sweep abilities cannot sweep
                        // P1's hand cards into P2's waitroom (caught by 100-deck sweep).
                        // Materialize true-limbo first: a chained re-yell's
                        // replaced batch can still be snapshot-only here.
                        game_state.materialize_limbo_revealed();
                        game_state.clear_revealed_cards();
                        game_state.current_turn_phase =
                            crate::game_state::TurnPhase::SecondAttackerNormal;
                        game_state.current_phase = Phase::Active;
                    } else {
                        Self::log_phase(game_state, "phase_live_set");
                        // Drop momentary Main-phase reveals (e.g. look-5
                        // reveal-into-hand) before entering the Live phase so
                        // they cannot bleed into LiveStart/LiveSuccess reveal
                        // pools (caught by 30-deck arena sweep).
                        game_state.materialize_limbo_revealed();
                        game_state.clear_revealed_cards();
                        game_state.current_turn_phase = crate::game_state::TurnPhase::Live;
                        game_state.current_phase = Phase::LiveCardSetFirstAttacker;
                    }
                }
                _ => {}
            }
        } else if game_state.current_turn_phase == crate::game_state::TurnPhase::Live {
            match game_state.current_phase {
                // Q72: Live card set phase can be done even with no members on stage.
                Phase::LiveCardSetFirstAttacker => {
                    game_state.current_phase = Phase::LiveCardSetSecondAttacker;
                }
                // Q104: When discarding N from top of deck with fewer than N cards,
                // refresh in between (handled by draw/peek functions automatically).
                Phase::LiveCardSetSecondAttacker => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::live_card_set");
                    game_state.player1.live_card_set_limit_reduction = 0;
                    game_state.player2.live_card_set_limit_reduction = 0;
                    tdbg!("PHASE_LIVE:0");
                    // Load-bearing: re-evaluates constant abilities (recalculate_constants)
                    // before the performance phase begins. Removing this breaks the
                    // Q127 heart-set+global tests and setsuna_pb1_heart_constant
                    // (e.g. q127_wien_leaves_stage_modifier_removed): constants must be
                    // freshly registered when LiveCardSet ends, or heart modifiers go stale.
                    Self::check_timing(game_state);
                    Self::log_phase(game_state, "phase_performance_first");
                    game_state.current_phase = Phase::FirstAttackerPerformance;
                    let first_attacker_id = game_state.first_attacker().id.clone();
                    let second_attacker_id = game_state.second_attacker().id.clone();
                    // Q213: a non-live card must LEAVE the live card zone BEFORE the
                    // ライブ開始時 abilities read it. Ruling:
                    // 「ライブ開始時能力が発動する前にメンバーカードは控え室に移動します。
                    // そのため、メンバーカードでは減りません。」
                    //
                    // Both performers, and NOT gated on `face_up` — that flag is set at the
                    // top of `execute_performance_phase`, which runs after this trigger, so
                    // routing the eviction through `check_invalid_live_cards` here would
                    // still be a no-op and the member would keep reducing. Constants are
                    // re-derived only if a card actually moved, since live-zone membership
                    // is exactly what they read.
                    //
                    // The SECOND `check_timing` below looks redundant — the first has just
                    // run, and this only fires because the eviction invalidated it. It is
                    // NOT: collapsing the pair into one (evict first, validate once) was
                    // tried behind `ab_flag("liveset_single_check")` and the A/B came back
                    // VOID — identical games failed, 169,561 actions against 169,462. So
                    // something depends on the state being validated on BOTH sides of the
                    // eviction, and it was not worth +1.1% to find out what.
                    // Both seats MUST be evicted. `.any()` short-circuits on the
                    // first `true`, so if the first attacker had junk to evict
                    // the second attacker's member cards stayed in the live zone.
                    // Rule 8.3.4 makes the reveal/evict each performer's own turn,
                    // so a second attacker's junk must leave too: otherwise rule
                    // 8.4.3.2 sees a non-empty zone, awards a free win, and rule
                    // 8.4.7 moves a MEMBER card into the success zone.
                    let Some(first_seat) = game_state.try_seat_index_by_id(&first_attacker_id)
                    else {
                        log::error!(
                            "first attacker id '{}' matches neither seat — skipping eviction",
                            first_attacker_id
                        );
                        return;
                    };
                    let Some(second_seat) = game_state.try_seat_index_by_id(&second_attacker_id)
                    else {
                        log::error!(
                            "second attacker id '{}' matches neither seat — skipping eviction",
                            second_attacker_id
                        );
                        return;
                    };
                    #[cfg(not(feature = "no_std"))]
                    let old_q213 = std::env::var("V15_OLD_Q213").as_deref() == Ok("1");
                    #[cfg(feature = "no_std")]
                    let old_q213 = false;
                    let evicted = if old_q213 {
                        [first_seat, second_seat]
                            .into_iter()
                            .any(|seat| Self::evict_non_live_from_live_slot(game_state, seat))
                    } else {
                        let a = Self::evict_non_live_from_live_slot(game_state, first_seat);
                        let b = Self::evict_non_live_from_live_slot(game_state, second_seat);
                        a || b
                    };
                    if evicted {
                        Self::check_timing(game_state);
                    }
                    // ver.1.09 rule 8.3.10: snapshot the live zones AFTER the 8.3.4
                    // eviction and BEFORE ライブ開始時 abilities (8.3.8). A live-start
                    // ability can empty a zone that previously held a live card; the
                    // performance phase for that seat must then end before the yell.
                    game_state.live_start_had_live_cards = [
                        !game_state.player1.live_card_zone.cards.is_empty(),
                        !game_state.player2.live_card_zone.cards.is_empty(),
                    ];
                    Self::trigger_live_start_abilities(game_state, &first_attacker_id);
                    Self::trigger_live_start_abilities(game_state, &second_attacker_id);
                    game_state.process_pending_auto_abilities(&first_attacker_id);
                    if game_state.has_pending_choice() {
                        return;
                    }
                    game_state.process_pending_auto_abilities(&second_attacker_id);
                    if game_state.has_pending_choice() {
                        // The `return` this needs was MISSING and the body was left empty, so a
                        // choice raised while the second attacker's abilities settled was
                        // ignored and the phase arm fell through to the next phase. The
                        // first-attacker call two lines up has always returned. Same rule,
                        // both seats: a prompt raised here stops the phase, because the
                        // performance phase that follows would otherwise run while an
                        // ability still owed the player a decision.
                        return;
                    }
                }
                Phase::FirstAttackerPerformance => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::first_performance");
                    Self::execute_performance_phase(game_state, true);
                }
                Phase::SecondAttackerPerformance => {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::second_performance");
                    Self::execute_performance_phase(game_state, false);
                }
                Phase::LiveVictoryDetermination => {
                    if game_state.game_result != crate::game_state::GameResult::Ongoing
                        || game_state.game_ended
                    {
                        return;
                    }
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("advance_phase::live_victory");
                    Self::execute_live_victory_determination(game_state);
                    if game_state.has_pending_choice() {
                        return;
                    }
                    game_state.clear_revealed_cards();
                    game_state.turn_limited_abilities_used.clear();
                    game_state.cannot_activate_members.clear();
                    game_state.cannot_live_players.clear();
                    game_state.wait_immune_members.clear();
                    game_state.live_start_had_live_cards = [false; 2];
                    // Considered-ability log is performance-window
                    // scoped: anything left after the second
                    // snapshot belongs to no review window.
                    game_state.considered_abilities.clear();
                    // Rule 9.6.2.1.2.1: only members deployed THIS turn are
                    // baton-protected. The set must reset each turn or no
                    // member is ever eligible for baton touch again (measured:
                    // 0 baton offers across every traced game).
                    game_state.player1.deployed_this_turn.clear();
                    game_state.player2.deployed_this_turn.clear();
                    // Round-scoped counters (「このターン」 spans both players'
                    // normal phases): cleared only here at the turn rollover.
                    game_state.player1.debut_count_this_turn = 0;
                    game_state.player2.debut_count_this_turn = 0;
                    if game_state.turn_number == u8::MAX {
                        if game_state.game_result == crate::game_state::GameResult::Ongoing {
                            game_state.game_result = crate::game_state::GameResult::Draw;
                        }
                        game_state.game_ended = true;
                        return;
                    }
                    game_state.turn_number += 1;
                    // Round-scoped activation history (「このターン…アクティブに
                    // していた場合」, Q203): spans both players' main phases and
                    // the live, ending exactly here at the turn rollover.
                    game_state.turn_state_changes.clear();
                    Self::log_turn_start(game_state);
                    Self::log_phase(game_state, "phase_active_first");
                    game_state.current_turn_phase =
                        crate::game_state::TurnPhase::FirstAttackerNormal;
                    game_state.current_phase = Phase::Active;
                    game_state.clear_card_movement_tracking();
                    game_state.check_expired_effects();
                    game_state.clear_live_scoped_state();
                    // The live/performance window ends here, AFTER expiry drops
                    // LiveEnd-scoped modifiers. `conservation.rs` cannot see a
                    // flag that outlives its phase: a pending performance never
                    // resumed, a yell flag left armed, a reveal buffer never
                    // drained. Check the exact boundary so the leak is
                    // attributed to the live that caused it, not to the first
                    // ability of the next turn.
                    if let Err(leaks) = game_state.check_phase_boundary_hygiene() {
                        log::error!("[PHASE_HYGIENE] {leaks}");
                        debug_assert!(false, "[PHASE_HYGIENE] {leaks}");
                    }
                }
                _ => {}
            }
        }
    }

    /// E6 extraction: reconcile `resolution_zone` with the performer's
    /// revealed cards before `check_live_success` drains it (formerly
    /// inline in `execute_performance_phase`).
    fn reconcile_resolution_zone(
        game_state: &GameState,
        resolution_zone: &mut ResolutionZone,
        performer_id: &str,
    ) {
    // Reconcile resolution_zone with game_state.revealed_cards for this
    // performer before check_live_success drains resolution_zone to waitroom:
    // - Cards already moved to waitroom by Dia/Daisuki/Mitsuki/MIRAI TICKET
    //   were removed from revealed_cards and MUST NOT be drained a second time.
    // - Cards newly revealed by re-yell / additional yell MUST be drained to
    //   waitroom at the end of check_live_success.
    // - Cards revealed IN PLACE MUST NOT be drained at all. `revealed_cards`
    //   is not "the cards that were yelled" — it is "the cards the UI should
    //   show as revealed", and a reveal that does not MOVE a card lands in
    //   it too. 「…を1枚まで公開して手札に加えてもよい」 (PL!SP-bp1-005-R 葉月
    //   恋) reveals the card AND puts it in hand; draining it pushed a copy
    //   into the waitroom while the original stayed in hand — exactly what
    //   the arena's card-conservation gate caught on a real game
    //   (`card 2903: expected 1, found 2 at ["p1.hand", "p1.waitroom"]`).
    //   The discriminator is the reveal KIND, not zone membership: a card
    //   id is shared by every copy of a print, so "is this id still in some
    //   zone" cannot tell the yelled copy apart from its siblings still in
    //   the deck. `RevealType::Ability` / `RevealType::Cost` mark reveals
    //   that leave the card where it is (or move it themselves, in which
    //   case it is already in a zone and draining would duplicate it);
    //   `Yell` / `ReYell` / `Untracked` mark cards that were taken off the
    //   deck and are in limbo until this drain.
    let Some(performer_seat) = game_state.try_seat_index_by_id(&performer_id) else {
        log::error!(
            "performer id '{}' matches neither seat — refusing revealed drain",
            performer_id
        );
        return;
    };
    let _ = resolution_zone.clear();
    for (idx, &cid) in game_state.revealed_cards.iter().enumerate() {
        let owned = game_state
            .revealed_card_meta
            .get(idx)
            .and_then(|m| m.owner)
            .is_none_or(|o| o == performer_seat);
        let revealed_in_place = game_state
            .revealed_card_meta
            .get(idx)
            .is_some_and(|m| {
                matches!(
                    m.reveal_type,
                    crate::game_state::RevealType::Ability
                        | crate::game_state::RevealType::Cost
                )
            });
        if owned && !revealed_in_place {
            resolution_zone.add_card_for_owner(cid, performer_seat);
        }
    }
    }

    /// Resume a performance phase that paused at Rule 8.3.14 while yell
    /// auto-abilities waited on choices. `None` = no pending phase (caller
    /// runs fresh); `Some(None)` = still paused on a choice (pending restored,
    /// caller returns); `Some(Some(setup))` = resumed state.
    fn resume_pending_performance(
        game_state: &mut GameState,
    ) -> Option<Option<PerfSetup>> {
        let pending = game_state.pending_performance.take()?;
        game_state.process_pending_auto_abilities(&pending.performer_id);
        if game_state.has_pending_choice() {
            game_state.pending_performance = Some(pending);
            return Some(None);
        }
        // If a re-yell / additional yell revealed new cards (re-arming
        // `yell_occurred`), scan once now that the previous ability's
        // ターン1回 limit has been recorded.
        if game_state.yell_occurred
            && game_state
                .pending_reyell_rebuild
                .as_ref()
                .is_some_and(|rb| rb.owner == pending.performer_id)
        {
            game_state.trigger_auto_abilities_for_player(&pending.performer_id);
            game_state.yell_occurred = false;
            game_state.process_pending_auto_abilities(&pending.performer_id);
            if game_state.has_pending_choice() {
                game_state.pending_performance = Some(pending);
                return Some(None);
            }
        }
        log::debug!(
            "[PERF_RESUME] performer={} is_first={} resuming after 8.3.14 choices",
            pending.performer_id,
            pending.is_first
        );
        let p = *pending;
        Some(Some(PerfSetup {
            performer_id: p.performer_id,
            drained: p.drained,
            turn: p.turn,
            nhm_flat: p.nhm_flat,
            yell_data: p.yell_data,
            resolution_zone: p.resolution_zone,
        }))
    }

    /// Fresh performance setup: rule 8.3.10 early end, yell (Phase A), reveal
    /// snapshot, and the 8.3.14 auto scan. `None` = the phase ended here
    /// (8.3.10 transition taken, or paused at 8.3.14 with `PendingPerformance`
    /// stored) and the caller must return.
    fn begin_fresh_performance(
        game_state: &mut GameState,
        is_first: bool,
    ) -> Option<PerfSetup> {
        // ver.1.09 rule 8.3.10: if a ライブ開始時 ability removed the last live
        // card AFTER 8.3.6 already saw a non-empty zone, the performance phase
        // ends here — no yell (8.3.12), no heart check (8.3.15/8.3.16), no live
        // success (8.3.18). Skipping only the TRANSITION preserves the pre-existing
        // Q32 empty-zone snapshot path for zones that started the turn empty.
        let early_performer = if is_first {
            game_state.first_attacker().id.clone()
        } else {
            game_state.second_attacker().id.clone()
        };
        let Some(early_seat) = game_state.try_seat_index_by_id(&early_performer).map(usize::from)
        else {
            log::error!(
                "early performer id '{}' matches neither seat — aborting performance phase",
                early_performer
            );
            return None;
        };
        let zone_now_empty = if early_performer == game_state.player1.id {
            game_state.player1.live_card_zone.cards.is_empty()
        } else {
            game_state.player2.live_card_zone.cards.is_empty()
        };
        if game_state
            .live_start_had_live_cards
            .get(early_seat)
            .copied()
            .unwrap_or(false)
            && zone_now_empty
        {
            log::debug!(
                "[RULE_8310] performer={} live zone emptied by ライブ開始時 ability — ending performance phase",
                early_performer
            );
            if is_first {
                Self::log_phase(game_state, "phase_performance_second");
                game_state.current_phase = Phase::SecondAttackerPerformance;
            } else {
                Self::log_phase(game_state, "phase_victory");
                game_state.current_phase = Phase::LiveVictoryDetermination;
            }
            return None;
        }
        let nhm_flat = Self::flatten_need_heart_modifiers(game_state);
        let player_id = if is_first {
            game_state.first_attacker().id.clone()
        } else {
            game_state.second_attacker().id.clone()
        };
        let performer = if game_state.player1.id.eq(&player_id) {
            &mut game_state.player1
        } else {
            &mut game_state.player2
        };
        performer.live_card_zone.set_face_up(true);
        // The live being performed is what causes the yell, so it is the reveal's
        // source. Captured here while `performer` is still borrowed; the yell loop
        // below runs after that borrow ends.
        let yell_source: Option<i16> = performer.live_card_zone.cards.first().copied();
        log::debug!(
            "[LIVE_REVEAL] performer={} cards={:?}",
            player_id,
            performer.live_card_zone.cards
        );
        Self::check_timing(game_state);
        let mut resolution_zone = game_state.resolution_zone.take_zone();
        let cannot_live = game_state.cannot_live_players.contains(&player_id);
        let Some(performer_seat) = game_state.try_seat_index_by_id(&player_id) else {
            log::error!(
                "performer id '{}' matches neither seat — aborting performance phase",
                player_id
            );
            return None;
        };
        let performer_slot = performer_seat + 1;
        let yell_count_delta: i32 = game_state
            .yell_count_modifiers
            .iter()
            .filter(|m| m.0 == performer_slot)
            .map(|m| m.1)
            .sum();
        let performer_id = player_id.clone();

        // Phase A: yell + blade heart (rules 8.3.10-8.3.12).
        // Borrow game_state fields directly (no clones) within a scope so the
        // borrows drop before later mutable game_state methods.
        let mut yell_data = {
            let card_db = &game_state.card_database;
            let player = if is_first {
                if game_state.player1.is_first_attacker {
                    &mut game_state.player1
                } else {
                    &mut game_state.player2
                }
            } else if game_state.player1.is_first_attacker {
                &mut game_state.player2
            } else {
                &mut game_state.player1
            };
            Self::player_perform_live(
                player,
                &mut resolution_zone,
                &performer_id,
                performer_seat,
                card_db,
                &game_state.mods,
                cannot_live,
                yell_count_delta,
            )
        };

        let turn = game_state.turn_number;
        let note_icons = yell_data.note_icons;

        // Collect revealed card IDs from resolution zone before success check drains it.
        let revealed_ids: Vec<i16> = core::mem::take(&mut yell_data.revealed_ids);
        log::debug!(
            "[YELL_DEBUG] pid={} is_first={} yell_delta={} revealed_ids={:?}",
            player_id,
            is_first,
            yell_count_delta,
            revealed_ids
        );
        let yell_owner: Option<u8> = Some(performer_seat);
        game_state.reveal_cards(
            &revealed_ids,
            yell_source,
            yell_owner,
            crate::game_state::RevealType::Yell,
            "yell",
        );
        Self::snapshot_initial_yell_reveals(game_state);
        let cheer_buf = game_state.cheer_revealed_cards_mut(&performer_id);
        for cid in &revealed_ids {
            cheer_buf.push(*cid);
        }
        game_state.set_cheer_count_by_id(&performer_id, note_icons);

        if !yell_data.moved_live_card_ids.is_empty() || !yell_data.refreshed_ids.is_empty() {
            let mut batch: SmallVec<[i16; 4]> = SmallVec::new();
            batch.extend(yell_data.moved_live_card_ids.drain(..));
            batch.extend(yell_data.refreshed_ids.drain(..));
            game_state.set_recently_moved_batch(batch, None);
        }

        // Rule 8.3.14: Check timing — auto abilities fire here.
        // "When you yell" abilities (re-yell, additional yell, heart gains)
        // MUST finish before 8.3.15-8.3.17 heart check runs.
        game_state.yell_occurred = !revealed_ids.is_empty();
        if !revealed_ids.is_empty() {
            game_state.emit_shadow(
                performer_seat,
                performer_seat,
                crate::game_state::EventKind::Yelled {
                    seat: performer_seat,
                    cards: revealed_ids.iter().copied().collect(),
                    re_yell: false,
                },
            );
        }
        game_state.trigger_auto_abilities_for_player(&performer_id);
        game_state.process_pending_auto_abilities(&performer_id);
        if game_state.has_pending_choice() {
            log::debug!(
                "[PERF_PAUSE] performer={} is_first={} pausing at 8.3.14 for pending choice",
                performer_id,
                is_first
            );
            game_state.pending_performance = Some(Box::new(
                crate::types::PendingPerformance {
                    is_first,
                    performer_id: performer_id.to_string(),
                    drained: false,
                    turn,
                    nhm_flat,
                    yell_data,
                    resolution_zone,
                },
            ));
            return None;
        }
        if Self::replay_park_performance() >= 1 {
            log::debug!(
                "[PERF_PARK] replay park after 8.3.14 yell scan performer={} is_first={}",
                performer_id,
                is_first
            );
            game_state.pending_performance = Some(Box::new(
                crate::types::PendingPerformance {
                    is_first,
                    performer_id: performer_id.to_string(),
                    drained: false,
                    turn,
                    nhm_flat,
                    yell_data,
                    resolution_zone,
                },
            ));
            return None;
        }
        Some(PerfSetup {
            performer_id: performer_id.to_string(),
            drained: false,
            turn,
            nhm_flat,
            yell_data,
            resolution_zone,
        })
    }

    #[cfg(feature = "serde_support")]
    pub(crate) fn set_replay_park_performance(stage: u8) {
        REPLAY_PARK_PERFORMANCE.store(stage, core::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn replay_park_performance() -> u8 {
        REPLAY_PARK_PERFORMANCE.load(core::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn execute_performance_phase(game_state: &mut GameState, is_first: bool) {
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("execute_performance_phase");

        // Resume a performance phase that paused at Rule 8.3.14 while yell
        // auto-abilities (`re_yell`, `perform_yell`, etc.) waited on choices;
        // otherwise build the fresh Phase-A (yell) state.
        let setup = match Self::resume_pending_performance(game_state) {
            Some(Some(setup)) => setup,
            Some(None) => return,
            None => match Self::begin_fresh_performance(game_state, is_first) {
                Some(setup) => setup,
                None => return,
            },
        };
        let PerfSetup {
            performer_id,
            drained,
            turn,
            nhm_flat,
            mut yell_data,
            mut resolution_zone,
        } = setup;
        game_state.yell_occurred = false;

        Self::apply_pending_reyell_rebuild(game_state, &performer_id, &mut yell_data);

        Self::reconcile_resolution_zone(game_state, &mut resolution_zone, &performer_id);

        // Replay park stage 2: pause after re-yell+reconcile, before
        // check_live_success drains resolution_zone — the resim frame
        // sequence presents drain as its own step after yell.
        // MEASURED WORSE than stage 1 for trace alignment (succ
        // mismatches 5->51 with ack stepping: resim yell presentation
        // lags engine yell by ~4 acks regardless of sub-stepping).
        // Retained flag-gated for future resim-cadence work; replay
        // currently runs stage 1.
        if Self::replay_park_performance() >= 2 && !drained {
            log::debug!(
                "[PERF_PARK2] replay park after re-yell/reconcile performer={} is_first={}",
                performer_id,
                is_first
            );
            game_state.pending_performance = Some(Box::new(
                crate::types::PendingPerformance {
                    is_first,
                    performer_id,
                    drained: true,
                    turn,
                    nhm_flat,
                    yell_data,
                    resolution_zone,
                },
            ));
            return;
        }

        // Rule 8.3.14-8.3.16: Heart calculation + live success check.
        // hm (captured above from player_perform_live) is reused here — same data.
        // NOTE: select the performer by ID, not by `is_first` position — when
        // rule 8.4.13 makes P2 the first attacker, `is_first == true` still
        // means "the FIRST attacker's window", and the first attacker is P2.
        let performer_is_p1 = performer_id == game_state.player1.id;
        let mut perf_data = {
            let current_ho = &game_state.mods.heart_override;
            let current_hcm = &game_state.mods.heart_color_multiplier;
            let current_hcopy = &game_state.mods.heart_copy;
            let player = if performer_is_p1 {
                &mut game_state.player1
            } else {
                &mut game_state.player2
            };
            Self::check_live_success(
                player,
                &mut resolution_zone,
                &game_state.card_database,
                &game_state.mods.need_heart_modifiers,
                current_ho,
                &game_state.mods.heart_modifiers,
                current_hcm,
                current_hcopy,
                yell_data,
            )
        };
        // player borrow ends here — game_state accessible again

        // If live cards moved to waitroom during the heart/live check
        // (requirement failure path), set recently_moved_cards and re-check
        // auto abilities so zone-change triggers fire (e.g. Riko BP6).
        let moved_live_card_ids = core::mem::take(&mut perf_data.moved_live_card_ids);
        if !moved_live_card_ids.is_empty() {
            game_state.set_recently_moved_batch(moved_live_card_ids.into(), None);
            game_state.trigger_auto_abilities_for_player(&performer_id);
            game_state.process_pending_auto_abilities(&performer_id);
        }

        drop(resolution_zone);
        let (perf_player_id, _perf_player) = if is_first {
            let p = game_state.first_attacker();
            (p.id.clone(), p)
        } else {
            let p = game_state.second_attacker();
            (p.id.clone(), p)
        };
        // Enrich member contributions from ability_applications before snapshot
        let mut mc = core::mem::take(&mut perf_data.member_contributions);
        let mut bd = crate::types::Breakdown {
            hearts: core::mem::take(&mut perf_data.heart_sources),
            blades: core::mem::take(&mut perf_data.blade_sources),
            allocations: core::mem::take(&mut perf_data.allocations),
            requirements: Vec::new(),
            transforms: Vec::new(),
            scores: Vec::new(),
        };
        let mut tas = Vec::new();
        let draw_effects_occurred = perf_data.draw_effects_occurred;
        Self::enrich_performance_snapshot(
            game_state,
            is_first,
            &perf_player_id,
            draw_effects_occurred,
            &mut mc,
            &mut bd,
            &mut tas,
        );

        let final_note_icons = perf_data.note_icons;
        let snap = crate::turn::live::build_snapshot(
            turn,
            &perf_player_id,
            perf_data,
            &game_state.card_database,
            final_note_icons,
            &nhm_flat,
            mc,
            bd,
            tas,
        );
        game_state.push_performance_snapshot(snap);
        let pid = perf_player_id;
        Self::scan_post_snapshot_autos(game_state, &pid, draw_effects_occurred);
        if is_first {
            Self::log_phase(game_state, "phase_performance_second");
            game_state.current_phase = Phase::SecondAttackerPerformance;
        } else {
            Self::log_phase(game_state, "phase_victory");
            game_state.current_phase = Phase::LiveVictoryDetermination;
        };
    }

    // Q16: First player determined by RPS. Q17: First player mulligans first.
    // Q18: Only one mulligan per player. Q19: Mulligan is optional (can skip).
    /// Answer index for hand-selection prompts (mulligan, live-card set):
    /// explicit indices win, else look the card id up in `player`'s hand.
    /// ONE definition shared by `handle_mulligan_selection` and
    /// `handle_live_card_selection`.
    ///
    /// C4 (fail-closed): an answer that names no card in that hand —
    /// missing on both channels, empty indices with no card id, an
    /// out-of-range index, or an id the hand does not hold — is an
    /// ERROR, mirroring `handle_set_live_card`. It used to substitute
    /// hand index 0, toggling an unchosen card into the mulligan /
    /// live set. An empty indices list falls through to the card-id
    /// channel (generated toggle actions carry both, consistently).
    fn resolve_hand_answer_index(
        player: &crate::player::Player,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<usize, String> {
        if let Some(indices) = card_indices.as_ref().filter(|v| !v.is_empty()) {
            let idx = indices[0];
            if idx >= player.hand.cards.len() {
                return Err(format!(
                    "hand selection index {idx} out of range ({} cards in hand)",
                    player.hand.cards.len()
                ));
            }
            return Ok(idx);
        }
        if let Some(cid) = card_id {
            return player
                .get_card_index_by_id(cid)
                .ok_or_else(|| "Selected card not found in hand".to_string());
        }
        Err("No card selected for hand selection".to_string())
    }

    /// Remove `idx` from a selection list. Returns true when something was
    /// removed (deselected). Callers push after their own limit checks —
    /// shared by the mulligan toggle and the limit-gated live-card toggle.
    fn deselect_index<const N: usize>(
        selected: &mut SmallVec<[u8; N]>,
        idx: usize,
    ) -> Result<bool, String>
    where
        [u8; N]: smallvec::Array<Item = u8>,
    {
        // C4/F7: an index that cannot even be stored is an error, not
        // a panic on a client-supplied answer.
        let v = u8::try_from(idx).map_err(|_| {
            format!("hand selection index {idx} out of range (selection storage is u8)")
        })?;
        if let Some(pos) = selected.iter().position(|&x| x == v) {
            selected.remove(pos);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Advance MulliganFirstAttacker → MulliganSecondAttacker → Active,
    /// logging turn start on entering Active. Returns false when the
    /// current phase isn't a mulligan phase (caller returns Ok early).
    /// Shared by confirmation and skip.
    fn advance_mulligan_phase(game_state: &mut GameState) -> bool {
        let is_second = game_state.current_phase == Phase::MulliganSecondAttacker;
        let next_phase = match game_state.current_phase {
            Phase::MulliganFirstAttacker => Phase::MulliganSecondAttacker,
            Phase::MulliganSecondAttacker => Phase::Active,
            _ => return false,
        };
        if is_second {
            Self::log_turn_start(game_state);
            Self::log_phase(game_state, "phase_active_first");
        }
        game_state.current_phase = next_phase;
        true
    }

    /// Sort + dedup indices for descending removal (so earlier removals
    /// don't shift later targets). Shared by both confirmation paths.
    fn deduped_desc(indices: Vec<usize>) -> Vec<usize> {
        let mut sorted = indices;
        sorted.sort_unstable();
        sorted.dedup();
        sorted.into_iter().rev().collect()
    }

    pub(crate) fn handle_mulligan_selection(
        game_state: &mut GameState,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<(), String> {
        // Resolve against the mulligan OWNER, not `active_player()`. They agree
        // while the phase is still live, but naming the owner explicitly keeps
        // the selection and the confirmation reading the same hand, which is
        // what made this bug invisible.
        let owner = game_state.mulligan_owner_index();
        let owner_player = match owner {
            Some(1) => &game_state.player2,
            _ => &game_state.player1,
        };
        let idx = Self::resolve_hand_answer_index(owner_player, card_id, card_indices)?;
        if !Self::deselect_index(&mut game_state.mulligan_selected_indices, idx)? {
            game_state.mulligan_selected_indices.push(
                u8::try_from(idx).map_err(|_| {
                    format!("hand selection index {idx} out of range (selection storage is u8)")
                })?,
            );
        }
        Ok(())
    }

    pub fn handle_mulligan_confirmation(
        game_state: &mut GameState,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<(), String> {
        // Capture the owner BEFORE the phase advances. `advance_mulligan_phase`
        // flips MulliganFirstAttacker -> MulliganSecondAttacker, after which
        // `active_player()` reports the other seat entirely, and the
        // replacement below was being applied to the OPPONENT's hand.
        let owner = game_state.mulligan_owner_index();
        if !Self::advance_mulligan_phase(game_state) {
            return Ok(());
        }
        // Use provided indices (from PVP/local selection) or fallback to server
        // state. An empty explicit list is treated as "not specified" so the
        // server-side selection is not silently discarded.
        let mulligan_indices: Vec<usize> = card_indices
            .filter(|v| !v.is_empty())
            .map(|v| v.to_vec())
            .unwrap_or_else(|| {
                game_state
                    .mulligan_selected_indices
                    .iter()
                    .map(|&i| i as usize)
                    .collect()
            });
        // Sort descending so removals don't shift other targets
        let mut removed_count = 0;
        let owner = owner.unwrap_or(0);
        let player = if owner == 0 {
            &mut game_state.player1
        } else {
            &mut game_state.player2
        };
        // Rule 6.2.1.6 (audit CR-5): the selected cards are SET ASIDE, the same
        // number is drawn from the TOP of the untouched main deck, and only
        // then are the set-aside cards moved into the main deck and the deck
        // shuffled. Putting them back first let a just-returned card be
        // redrawn into the replacement hand.
        let mut set_aside = Vec::new();
        for &idx in Self::deduped_desc(mulligan_indices).iter() {
            if idx < player.hand.cards.len() {
                let card = player.hand.remove_at(idx);
                set_aside.push(card);
            }
        }
        removed_count = set_aside.len();
        for _ in 0..removed_count {
            if let Some(card) = player.main_deck.draw() {
                player.hand.add_card(card);
            }
        }
        for card in set_aside {
            player.main_deck.add_to_bottom(card);
        }
        player.main_deck.shuffle();
        game_state.mulligan_selected_indices.clear();
        log::debug!("Mulligan confirmed: {} cards mulliganed", removed_count);
        Ok(())
    }

    pub(crate) fn handle_mulligan_skip(game_state: &mut GameState) -> Result<(), String> {
        game_state.mulligan_selected_indices.clear();
        Self::advance_mulligan_phase(game_state);
        Ok(())
    }

    pub(crate) fn handle_set_live_card(
        game_state: &mut GameState,
        card_id: Option<i16>,
    ) -> Result<(), String> {
        let cid = card_id.ok_or("No card selected for live card set")?;
        // NOTE: this one-shot entry point deliberately does NOT type-check.
        // It is not reachable from the live-set menu (`generate_live_card_set_
        // actions` emits `SelectLiveCard` toggles, and both `handle_live_card_
        // selection` and `handle_live_card_confirmation` reject non-live
        // cards); it is the sanctioned way to stage the "non-live card in the
        // live zone" states that Q213/Q112/Q113 are about, which
        // `check_invalid_live_cards` then evicts before ライブ開始時.
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!(
                "[SET_LIVE] phase={:?} cid={}",
                game_state.current_phase,
                cid
            );
        }
        let player = game_state.active_player_mut();
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!(
                "[SET_LIVE] hand.len={} live_zone_before={:?}",
                player.hand.cards.len(),
                player.live_card_zone.cards
            );
        }
        let idx = player
            .get_card_index_by_id(cid)
            .ok_or("Selected card not found in hand")?;
        if !player.hand.cards.is_empty() && idx < player.hand.cards.len() {
            let card = player.hand.remove_at(idx);
            player.live_card_zone.set_face_up(false);
            if player.live_card_zone.cards.len() >= MAX_LIVE_CARDS {
                return Err("Live card zone is full".to_string());
            }
            player.live_card_zone.add_card(card);
            if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                log::debug!(
                    "[SET_LIVE] live_zone_after={:?}",
                    player.live_card_zone.cards
                );
            }
            Ok(())
        } else {
            Err("Invalid card selection".to_string())
        }
    }

    pub(crate) fn handle_live_card_selection(
        game_state: &mut GameState,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<(), String> {
        let idx =
            Self::resolve_hand_answer_index(game_state.active_player(), card_id, card_indices)?;
        if Self::deselect_index(&mut game_state.live_card_selected_indices, idx)? {
            return Ok(());
        }
        // Rule 8.2.2 / 8.2.4: 「自身の**手札のカード**を3枚まで選んで裏向きに
        // 自身のライブカード置き場に置き」 — ANY hand card may be selected.
        // Non-live cards are legitimate here; rule 8.3.4 evicts them at the
        // start of the performance phase (`check_invalid_live_cards`).
        let player = game_state.active_player();
        let reduction: i32 = From::from(player.live_card_set_limit_reduction);
        let max_allowed =
            usize::try_from((i32::try_from(MAX_LIVE_CARDS).unwrap() - reduction).max(0)).unwrap();
        if game_state.live_card_selected_indices.len() >= max_allowed {
            return Err("Cannot select more live cards: limit reached".to_string());
        }
        game_state.live_card_selected_indices.push(
            u8::try_from(idx).map_err(|_| {
                format!("hand selection index {idx} out of range (selection storage is u8)")
            })?,
        );
        Ok(())
    }

    pub(crate) fn handle_live_card_confirmation(
        game_state: &mut GameState,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<(), String> {
        let is_second = matches!(game_state.current_phase, Phase::LiveCardSetSecondAttacker);
        let live_indices: Vec<usize> =
            card_indices
                .filter(|v| !v.is_empty())
                .map(|v| v.to_vec())
                .unwrap_or_else(|| {
                game_state
                    .live_card_selected_indices
                    .iter()
                    .map(|&i| usize::from(i))
                    .collect()
            });
        // Sort descending so removals don't shift other targets.
        // Rule 8.2.2 / 8.2.4 allow any hand card here, so there is nothing to
        // validate by card type; the limit check below is the only constraint.
        let placed = {
            let player = game_state.active_player_mut();
            player.live_card_zone.set_face_up(false);
            // Rule 8.2.2 / 8.2.4: the same cap the selection toggle enforces
            // (MAX_LIVE_CARDS minus any live-set limit reduction). Using the
            // bare cap here let a reduced limit be honoured while choosing and
            // ignored when the choice was committed (audit CR-6).
            let max_live = MAX_LIVE_CARDS
                .saturating_sub(usize::from(player.live_card_set_limit_reduction))
                .saturating_sub(player.live_card_zone.cards.len());
            let mut placed = 0usize;
            for &idx in Self::deduped_desc(live_indices).iter() {
                if placed >= max_live {
                    break;
                }
                if idx < player.hand.cards.len() {
                    let card = player.hand.remove_at(idx);
                    player.live_card_zone.add_card(card);
                    placed += 1;
                }
            }
            placed
        };
        // Rule 10.2.2.1: a replacement draw that finds the deck empty refreshes
        // from the waitroom before the NEXT draw. `draw_card` alone does not
        // refresh, and the `let _` discarded the empty-deck signal: the draws
        // were lost until the phase advance refreshed later, which never
        // replays them. Same pattern as the cheer check.
        let active_id = game_state.active_player().id.clone();
        for _ in 0..placed {
            let needs_refresh = {
                let p = game_state.active_player();
                p.main_deck.cards.is_empty() && !p.waitroom.cards.is_empty()
            };
            if needs_refresh {
                game_state.refresh_seat_recording_moves(&active_id);
            }
            let _ = game_state.active_player_mut().draw_card();
        }
        game_state.live_card_selected_indices.clear();
        if is_second {
            Self::advance_phase(game_state);
        } else {
            game_state.current_phase = Phase::LiveCardSetSecondAttacker;
        }
        log::debug!("Live card confirmation: {} cards placed", placed);
        Ok(())
    }

    pub(crate) fn handle_live_card_skip(game_state: &mut GameState) -> Result<(), String> {
        game_state.live_card_selected_indices.clear();
        match game_state.current_phase {
            Phase::LiveCardSetFirstAttacker => {
                game_state.current_phase = Phase::LiveCardSetSecondAttacker;
            }
            Phase::LiveCardSetSecondAttacker => {
                Self::advance_phase(game_state);
            }
            _ => {}
        }
        Ok(())
    }

    // Q70: An area that had a member placed in it this turn cannot have another
    // member placed in it by any means. Q71: If the member leaves the area,
    // the now-empty area can receive a new member the same turn.
    // Q87: Baton touch can be performed multiple times per turn, but a member
    // who entered via baton touch cannot baton touch again that turn.
    /// Double-baton play: replace BOTH specified members, pay the combined
    /// cost, place the card, and fire debut/auto triggers. Extracted from
    /// `handle_play_member_to_stage`, which resumes with the single path.
    #[allow(clippy::too_many_arguments)]
    fn play_double_baton(
        game_state: &mut GameState,
        card_id: i16,
        card_no: &str,
        player_id: &str,
        idx: usize,
        area: crate::zones::MemberArea,
        db_areas: [crate::zones::MemberArea; 2],
        card_db: &crate::card::CardDatabase,
    ) -> Result<(), String> {
        // Calculate cost before modifying state
        let combined_reduction: u8 = {
            let player = game_state.active_player();
            db_areas
                .iter()
                .filter_map(|&area| {
                    player.stage.get_area(area).map(|cid| {
                        // Include constant cost modifiers (parity with single-baton
                        // payment in core/player.rs). Missing data stays 0.
                        card_db
                            .get_card(cid)
                            .and_then(|c| c.cost)
                            .map(|base| {
                                // Q326: parity with single-baton payment
                                // (below) and with the offered price in
                                // game_setup::stage_play_cost. The +1 baton
                                // bonus only applies to a μ's arriver — omitting
                                // it here under-charged double batons while the
                                // action generator advertised the full price.
                                let modifier = game_state.mods.get_cost_modifier(cid)
                                    + crate::ability::util::baton_grant_adjustment(
                                        game_state, cid, card_id,
                                    );
                                crate::constants::floored_cost(base, modifier)
                            })
                            .unwrap_or(0)
                    })
                })
                .sum()
        };
        // Single source of truth for the played card's own cost (conditions +
        // set-override included — the old hand-rolled `card_cost − reduction`
        // missed set-override). Baton replacement then subtracts as usual.
        let final_cost = crate::ability::util::compute_play_cost(game_state, card_id, card_db)
            .saturating_sub(combined_reduction);
        // Check cannot_baton_touch protection for each target member BEFORE any
        // energy is paid. This block used to sit after `pay_energy`, so a refused
        // baton touch returned Err with the cost already spent and nothing played.
        // Generation filters protected areas out of `double_baton_options`, so the
        // path was unreachable from the arena, but a direct (web UI / stale) call
        // could corrupt the board. Validation is read-only, so hoisting it is safe.
        {
            let player = game_state.active_player();
            for &area2 in &db_areas {
                if let Some(existing_card_id) = player.stage.get_area(area2) {
                    let has_protection =
                        card_db
                            .get_card(existing_card_id)
                            .is_some_and(|existing_card| {
                                crate::ability::util::has_cannot_baton_touch_protection(
                                    card_db,
                                    card_id,
                                    existing_card,
                                )
                            });
                    if has_protection {
                        return Err(
                            "Cannot baton touch: member has baton touch discard protection"
                                .to_string(),
                        );
                    }
                }
            }
        }
        if final_cost > 0 {
            let player = game_state.active_player_mut();
            if player.energy_zone.active_count() < final_cost {
                return Err("Not enough energy to play this card".to_string());
            }
            player.energy_zone.pay_energy(final_cost)?;
        }
        game_state.last_play_cost_paid = Some(final_cost);
        // Replace both specified members first
        let (double_replaced_ids, double_member_under, double_energy_under): (
            Vec<i16>,
            Vec<i16>,
            Vec<i16>,
        ) = {
            let player = game_state.active_player_mut();
            let mut replaced = Vec::new();
            let mut member_under = Vec::new();
            let mut energy_under = Vec::new();
            for &area2 in &db_areas {
                if let Some(existing_card_id) = player.stage.get_area(area2) {
                    let (_removed, mu, eu) =
                        player.remove_member_from_stage_with_recycling(area2 as usize, card_db);
                    member_under.extend(mu);
                    energy_under.extend(eu);
                    player.waitroom.add_card(existing_card_id);
                    replaced.push(existing_card_id);
                }
            }
            (replaced, member_under, energy_under)
        };
        for &replaced_id in &double_replaced_ids {
            // B2: typed choke point — alias drift ("energy"/"energy_zone" etc) dies here
            game_state.push_movement_event_typed(
                replaced_id,
                crate::types::ZoneId::Stage,
                crate::types::ZoneId::Waitroom,
                Some(card_id),
                player_id,
                false,
            );
        }
        // Rule 10.5.3-10.5.4: the under-cards of every replaced member
        // are placed to the waitroom / energy deck by the same baton
        // touch, so record them with the same cause (the arriving card).
        game_state.record_under_card_recycling(
            player_id,
            &double_member_under,
            &double_energy_under,
            Some(card_id),
        );
        // Track the non-placement vacated area for empty_area deployment
        let other_vacated = if db_areas[0] != area {
            Some(db_areas[0] as usize)
        } else {
            Some(db_areas[1] as usize)
        };
        game_state.last_vacated_stage_area = other_vacated.map(|v| u8::try_from(v).unwrap());
        // Remove card from hand
        let player = game_state.active_player_mut();
        player.hand.remove_at(idx);
        // Place card in chosen placement area
        player.stage.set_slot(area as usize, card_id);
        // Rule 9.6.2.1.2.1: Card came from hand (non-stage), track it.
        // remove_member_from_stage_with_recycling already cleaned up the old card IDs.
        player.track_deployment(card_id);
        // Record 2 baton touches
        for _ in 0..2 {
            game_state.record_baton_touch(player_id, Some(card_id));
        }
        game_state.record_baton_touch_arrival(card_id, &double_replaced_ids);
        game_state.baton_touch_replaced_member_id = {
            let player = game_state.active_player();
            player.waitroom.cards.last().copied()
        };
        game_state.active_player_mut().debut_count_this_turn += 1;
        game_state.record_card_appearance(card_id, "hand");
        game_state.baton_touch_arriving_card_id = Some(card_id);

        Self::trigger_debut_abilities(game_state, player_id, card_no, final_cost, true, Some(card_id));
        Self::trigger_auto_abilities_for_player(game_state, player_id);
        // Fail-closed: skip only the opponent scan on an unresolvable id;
        // the player's own pending autos and the recalc below still run.
        match game_state.try_opponent_id(player_id) {
            Some(db_opponent_id) => {
                Self::trigger_auto_abilities_for_player(game_state, &db_opponent_id);
            }
            None => {
                log::error!(
                    "[DOUBLE_BATON] unresolvable player '{}' — skipping opponent auto scan (wrong-player guard)",
                    player_id
                );
            }
        }
        game_state.process_pending_auto_abilities(player_id);
        tdbg!("PHASE_AUTO:0 recalc");
        game_state.recalculate_constants();
        tdbg!("PHASE_AUTO:1 recalc OK");

        log::debug!("[TRACK_MOVE] card_id={} player_id={}", card_id, player_id);
        Ok(())
    }

    /// After a baton-touch play, queue the Debut trigger of every stage
    /// member carrying a BatonTouch ability. Extracted from
    /// `handle_play_member_to_stage`.
    fn trigger_baton_touch_abilities(game_state: &mut GameState, player_id: &str) {
        for area in crate::zones::MemberArea::ALL {
            let card_no = if let Some(card_id) = game_state.active_player().stage.get_area(area) {
                if let Some(card) = game_state.card_database.get_card(card_id) {
                    let bt_card_id = card_id;
                    // One borrowed pass: the filter and the map used to resolve
                    // the same ability twice (an `Arc::clone` each — an atomic
                    // RMW on a shared cache line). `resolve_ability!` peeks the
                    // decode slot and only falls back to `resolve()` on a cold
                    // slot (or on `no_std`, which has no cache).
                    card.abilities
                        .iter()
                        .filter_map(|ar| {
                            let ability_owned;
                            let ability = crate::resolve_ability!(ar, ability_owned);
                            ability
                                .has_trigger(crate::triggers::TriggerKind::BatonTouch)
                                .then(|| {
                                    (
                                        format!("{}_{}", card.card_no, ability.full_text),
                                        // `ArcStr` handle, not a fresh String —
                                        // `trigger_auto_ability` takes one now.
                                        card.card_no.clone(),
                                        bt_card_id,
                                    )
                                })
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            for (ability_id, card_no, bt_card_id) in card_no {
                game_state.trigger_auto_ability(
                    ability_id,
                    crate::game_state::AbilityTrigger::Debut,
                    player_id,
                    Some(card_no),
                    Some(bt_card_id),
                    None,
                    None,
                );
            }
        }
    }

    pub fn handle_play_member_to_stage(
        game_state: &mut GameState,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>, // For double baton: [area1_idx, area2_idx]
        stage_area: Option<crate::zones::MemberArea>,
        use_baton_touch: Option<bool>,
    ) -> Result<(), String> {
        let use_baton_touch_opt = use_baton_touch;

        // Clear stale PLAY-scoped baton touch state from any previous action
        // this turn. Turn-scoped history (arriving ids, per-player counts)
        // survives so same-turn baton plays accumulate.
        game_state.clear_play_scoped_baton_touch();
        game_state.last_play_cost_paid = None;

        let card_db = game_state.card_database.clone();

        // No recalculate_constants() here, deliberately.
        //
        // This used to recompute every constant ability before paying cost.
        // It was redundant: the engine recalculates constants at the point
        // state changes, not at the point state is read. There are ~17 such
        // sites across the ability/effect/move-card/cost paths, plus
        // `check_timing` on every phase advance (turn/actions/mod.rs) and one
        // at the end of this same function after the card lands. So whatever
        // happened immediately before this play already refreshed them, and
        // the values used for cost payment are current either way.
        //
        // Recomputing here cost a full constant re-evaluation on every member
        // play (measured ~1.9us, 34k calls per 78k-action benchmark, ~3% of
        // engine self time) to arrive at the same answer. Removing it keeps
        // the full suite green and does not change any action's outcome.
        tdbg!("PHASE_EXEC:1 constants current");

        // Resolve the hand card and evaluate the ver.1.09 cannot-play gate
        // (PL!HS-bp8-005) through immutable borrows BEFORE taking the mutable
        // player borrow — the mutable borrow must span the area selection
        // below, and the gate re-reads game_state.
        let card_id = {
            let player = game_state.active_player();
            let idx = if let Some(cid) = card_id {
                player
                    .get_card_index_by_id(cid)
                    .ok_or_else(|| format!("Card with id {} not found in hand", cid))?
            } else {
                player
                    .hand
                    .cards
                    .iter()
                    .position(|c| card_db.get_card(*c).is_some_and(|card| card.is_member()))
                    .ok_or_else(|| "No member cards in hand".to_string())?
            };
            (player.hand.cards[idx], idx)
        };
        let (card_id, hand_index) = card_id;

        // ver.1.09 (PL!HS-bp8-005): hard gate at execution time — the card
        // cannot be played while its constant cannot_play condition holds.
        // Defense in depth: action generation already filters this out.
        if crate::ability::util::is_constant_cannot_play(game_state, card_id) {
            return Err(format!(
                "Card {} cannot be played (constant cannot_play restriction active)",
                card_id
            ));
        }

        let player = game_state.active_player_mut();
        // Check if double baton: card_indices provides the 2 area indices to replace
        let double_baton_areas: Option<[crate::zones::MemberArea; 2]> =
            card_indices.as_ref().and_then(|indices| {
                if indices.len() == 2 {
                    Some([
                        crate::zones::MemberArea::ALL[indices[0]],
                        crate::zones::MemberArea::ALL[indices[1]],
                    ])
                } else {
                    None
                }
            });

        let area = if let Some(ref db_areas) = double_baton_areas {
            // For double baton, stage_area specifies which of the 2 vacated areas to place in
            stage_area.unwrap_or(db_areas[0])
        } else {
            stage_area.unwrap_or_else(|| {
                if let Some(empty) = crate::zones::MemberArea::ALL
                    .iter()
                    .find(|&&a| player.stage.get_area(a).is_none())
                {
                    *empty
                } else {
                    crate::zones::MemberArea::ALL[0]
                }
            })
        };

        // `card_no` is the printed card number. It is only ever read by
        // `trigger_debut_abilities` in its `card_id == None` fallback
        // (this caller always passes `Some(card_id)`, so the fallback is
        // not taken) and by a `log::trace!` that is compiled out in
        // release — so it is borrowed from the interned `ArcStr` in the
        // card database rather than cloned into a fresh `String` on every
        // one of the ~122k member plays per benchmark.
        let card_no: &str = card_db
            .get_card(card_id)
            .map(|c| c.card_no.as_deref())
            .unwrap_or_default();
        let player_id = player.id.clone();

        // Play-time optional cost reduction (常時「このカードをプレイする際…コストは減る」).
        // e.g. ミア PL!N-bp7-011 ab#1: shuffle all waitroom member cards to deck bottom,
        // if you do this card's cost is reduced by the stated amount.
        if let Some(play) = Self::play_time_cost_reduction_hook(
            game_state,
            card_id,
            area,
            use_baton_touch_opt,
            card_indices.as_ref(),
        )? {
            game_state.play_time_cost_play = Some(play);
            return Ok(());
        }

        // If double baton with explicit areas (card_indices from UI), replace ALL specified members
        // BEFORE placing the card. Single baton via the area buttons stays single — the
        // constant ability (play_baton_touch, count>1) is offered as separate gold buttons.
        if let Some(db_areas) = double_baton_areas {
            return Self::play_double_baton(
                game_state, card_id, card_no, &player_id, hand_index, area, db_areas, &card_db,
            );
        }

        // Resolve the cost modifier for the member that baton touch would replace
        // at `area` (if any) using disjoint immutable reads. This replaces the
        // previous full `game_state.mods.clone()` per action: move_card_from_hand_to_stage
        // only reads a single cost modifier from `mods`, so pass just that scalar.
        let replaced_member_cost_mod = game_state
            .active_player()
            .stage
            .get_area(area)
            .map(|cid| {
                // Q326: the +1 baton bonus is only valid for a μ's arriver.
                game_state.mods.get_cost_modifier(cid)
                    + crate::ability::util::baton_grant_adjustment(game_state, cid, card_id)
            })
            .unwrap_or(0);
        // Full play cost (reductions incl. conditions + set-override), computed
        // HERE while the card is still in hand so per-unit hand counts are
        // pre-removal — same semantics as generation and as the old
        // post-removal `len() + 1`. util::compute_play_cost is the single
        // source of truth (Q155: no success-zone increase term).
        let computed_play_cost = crate::ability::util::compute_play_cost(
            game_state,
            card_id,
            &card_db,
        );

        let player = game_state.active_player_mut();
        let (
            cost_paid,
            baton_touch_used,
            replaced_member_cost,
            replaced_member_id,
            baton_member_under,
            baton_energy_under,
        ) = player
            .move_card_from_hand_to_stage(
                hand_index,
                area,
                use_baton_touch_opt,
                &card_db,
                replaced_member_cost_mod,
                computed_play_cost,
            )?;
        game_state.last_play_cost_paid = Some(cost_paid);
        log::debug!(
            "[PLAY_MEMBER] card={} area={:?} req_baton={:?} baton_used={} replaced={:?} cost_paid={}",
            card_id,
            area,
            use_baton_touch_opt,
            baton_touch_used,
            replaced_member_id,
            cost_paid
        );
        game_state.baton_touch_zero_cost = baton_touch_used && cost_paid == 0;
        game_state.baton_touch_replaced_member_cost = replaced_member_cost;
        game_state.baton_touch_replaced_member_id = replaced_member_id;

        // Q335 — baton touch step 2 (old card → waitroom) precedes step 4
        // (new card → stage). A state-based 自動 such as 徒町小鈴's
        // 「ほかの『DOLLCHESTRA』がいないとき、このメンバーを控え室に置く」
        // must observe the transient window: the old member is gone and the
        // arriver has not landed yet. Restore that window briefly, let the
        // state-based autos fire, then put the arriver back. Q336's
        // effect-placement path never passes through this block, so it does
        // NOT create the window (the printed いいえ is preserved).
        if baton_touch_used && replaced_member_id.is_some() {
            let slot = area as usize;
            let arriver = game_state.active_player().stage.stage[slot];
            game_state.active_player_mut().stage.set_slot(slot, -1);
            Self::trigger_auto_abilities_for_player(game_state, &player_id);
            game_state.process_pending_auto_abilities(&player_id);
            game_state.active_player_mut().stage.set_slot(slot, arriver);
        }

        // Replacement appearance rules (PL!-pb2-002-PP 絢瀬絵里): resolved ONCE, here,
        // as the card lands. Deliberately not a constant — see
        // GameState::replacement_appear_wait_applies. Checked after
        // move_card_from_hand_to_stage so the card is on the stage (the rule is
        // about the area) and before any ability trigger can observe the orientation.
        if game_state.replacement_appear_wait_applies(card_id, area as usize) {
            game_state.set_orientation(card_id, "wait");
        }

        // Per Q24, baton touch step 2 (old card → waitroom) happens before step 4
        // (new card → stage). Enqueue movement-based triggers BEFORE appearance
        // triggers so they resolve first when process_pending runs below.
        // Fail-closed opponent id: `None` skips only the two opponent
        // auto scans below (baton-touch enqueue + appearance scan); the
        // player's own triggers, processing and recalc still run. It
        // never defaults to player1.
        let opponent_id = game_state.try_opponent_id(&player_id);
        if opponent_id.is_none() {
            log::error!(
                "[PLAY_MEMBER] unresolvable player '{}' — skipping opponent auto scans (wrong-player guard)",
                player_id
            );
        }
        if baton_touch_used {
            game_state.record_baton_touch(&player_id, Some(card_id));
            match replaced_member_id {
                Some(rid) => game_state.record_baton_touch_arrival(card_id, &[rid]),
                None => game_state.record_baton_touch_arrival(card_id, &[]),
            }
            game_state.baton_touch_arriving_card_id = Some(card_id);
            if let Some(replaced_id) = replaced_member_id {
                game_state.push_movement_event_typed(
                    replaced_id,
                    crate::types::ZoneId::Stage,
                    crate::types::ZoneId::Waitroom,
                    Some(card_id),
                    &player_id,
                    false,
                );
            }
            // Rule 10.5.3-10.5.4: the replaced member's under-cards are
            // placed to the waitroom / energy deck by the same baton
            // touch. Record them with the same cause (the arriving card)
            // so the 「…控え室に置かれたとき」 watchers fire.
            game_state.record_under_card_recycling(
                &player_id,
                &baton_member_under,
                &baton_energy_under,
                Some(card_id),
            );
            // Enqueue movement-triggered auto abilities (baton_touch, discard, etc.)
            // but do NOT process yet — let them queue before appearance triggers.
            Self::trigger_auto_abilities_for_player(game_state, &player_id);
            if let Some(opponent_id) = &opponent_id {
                Self::trigger_auto_abilities_for_player(game_state, opponent_id);
            }
        } else if let Some(replaced_id) = replaced_member_id {
            // Q336: non-baton play into an occupied area. The new member is ALREADY
            // on stage when rule 10.5.1 sends the old occupant (+ its under-cards)
            // to waitroom, so there is NO transient empty-slot window (unlike Q335).
            game_state.push_movement_event_typed(
                replaced_id,
                crate::types::ZoneId::Stage,
                crate::types::ZoneId::Waitroom,
                None,
                &player_id,
                false,
            );
            game_state.record_under_card_recycling(
                &player_id,
                &baton_member_under,
                &baton_energy_under,
                None,
            );
        }

        // Phase 2: record appearance and debut triggers
        game_state.active_player_mut().debut_count_this_turn += 1;
        game_state.record_card_appearance(card_id, "hand");

        // Track area move for movement_condition "moves"
        log::debug!("[TRACK_MOVE] card_id={} player_id={}", card_id, player_id);

        Self::trigger_debut_abilities(
            game_state,
            &player_id,
            card_no,
            cost_paid,
            baton_touch_used,
            Some(card_id),
        );
        Self::trigger_auto_abilities_for_player(game_state, &player_id);
        if let Some(opponent_id) = &opponent_id {
            Self::trigger_auto_abilities_for_player(game_state, opponent_id);
        }
        // Process ALL queued abilities now: movement-triggered (baton_touch, etc.)
        // are ahead of appearance-triggered in the queue, so they resolve first.
        game_state.process_pending_auto_abilities(&player_id);
        tdbg!("PHASE_AUTO2:0 recalc");
        game_state.recalculate_constants();
        tdbg!("PHASE_AUTO2:1 recalc OK");

        if baton_touch_used {
            Self::trigger_baton_touch_abilities(game_state, &player_id);
        }

        // Discard triggers are handled by the unified moved-cards scan
        // inside trigger_auto_abilities_for_player_with_event.
        if replaced_member_id.is_some() {
            game_state.process_pending_auto_abilities(&player_id);
        }

        // LL-bp7-001: clear one-time set-cost after use (otherwise it would persist forever
        // because recalculate_constants skips play_time costs).
        game_state.mods.remove_cost_modifier_set(card_id);

        Ok(())
    }

    /// Play-time optional cost reduction hook (常時「このカードをプレイする際…コストは減る」).
    ///
    /// Three-phase, because the two printed shapes pay differently:
    ///  - First entry (no saved play state): if the card being played has a
    ///    play-time cost-reduction ability **and its payment is affordable**,
    ///    offer the optional choice and return `Some` (play pauses).
    ///  - Re-entry with the choice accepted and a SELECTION payment still
    ///    unpicked: raise the card-selection prompt and pause again.
    ///  - Re-entry with everything answered: charge the payment, apply the
    ///    reduction, then return `None` so the normal play (cost payment)
    ///    continues.
    ///
    /// The payment is not optional bookkeeping: docs/FINDINGS.md PLT was open
    /// precisely because the −2 existed as a passive aura that nothing ever
    /// paid for. `is_play_time_cost` keeps it out of the constant pass, so this
    /// hook is now the ONLY way the reduction can ever apply — which makes
    /// "accepted but unpaid" unrepresentable rather than merely untested.
    fn play_time_cost_reduction_hook(
        game_state: &mut GameState,
        card_id: i16,
        area: crate::zones::MemberArea,
        use_baton_touch: Option<bool>,
        card_indices: Option<&smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<Option<crate::game_state::PlayTimeCostPlay>, String> {
        let player_id = game_state.active_player().id.clone();
        let plan = Self::play_time_reduction_plan(game_state, card_id);
        let alt_cost = Self::play_time_alt_cost_chars(game_state, card_id);

        // Re-entry: we already offered the choice and it was answered.
        if let Some(play) = game_state.play_time_cost_play.take() {
            // PEEKED, not taken: the WaitStage payment needs a second prompt,
            // and clearing the answer here would make the resume after that
            // prompt look like a decline. It is cleared once, at the end.
            let accepted = game_state.play_time_cost_reduction_accepted.unwrap_or(false);
            if accepted {
                match plan {
                    Some(PlayTimeReduction::ShuffleWaitroom { amount }) => {
                        Self::apply_play_time_cost_reduction(
                            game_state,
                            &player_id,
                            card_id,
                            amount,
                            "waitroom members shuffled to deck bottom",
                        );
                        Self::shuffle_waitroom_members_to_deck_bottom(game_state, &player_id);
                    }
                    Some(PlayTimeReduction::WaitStage {
                        amount,
                        count,
                        distinct_name,
                        ref group,
                    }) => {
                        // The payment is a CHOICE (which members to wait), so it
                        // is a second prompt rather than a silent pick: waiting
                        // the wrong member is a real cost to the player.
                        let picked = match game_state.play_time_cost_selection.take() {
                            Some(picked) => {
                                // The pause below set this to name the acting
                                // context for "self"; nothing is activating now.
                                game_state.activating_card = None;
                                picked
                            }
                            None => {
                                let candidates = Self::wait_stage_payment_candidates(
                                    game_state,
                                    distinct_name,
                                    group.as_deref(),
                                );
                                // The prompt's target is "self", and the play is
                                // still being paid for, so nothing is on the
                                // ability queue yet and no activating card is
                                // set: `self` resolved to NOTHING, the candidate
                                // list came out empty and the only offered
                                // action was an empty placeholder. The card
                                // being played is the acting context here.
                                game_state.activating_card = Some(card_id);
                                game_state.ability_queue.pause_for_choice(
                                    crate::ability::types::Choice::select_cards(
                                        "stage",
                                        usize::from(count),
                                        format!(
                                            "Select {count} member(s) to wait as the play cost"
                                        ),
                                        false,
                                    )
                                    .card_type(Some("member_card".to_string()))
                                    .group(group.clone())
                                    .filtered_indices(Some(candidates))
                                    .description_ja(Some(format!(
                                        "プレイ時コストとしてウェイトにするメンバーを{count}人選んでください"
                                    )))
                                    .build(),
                                );
                                // `Some` — the caller re-arms
                                // `play_time_cost_play` and pauses the play.
                                return Ok(Some(play));
                            }
                        };
                        let waited: Vec<i16> = picked
                            .iter()
                            .filter_map(|&idx| {
                                game_state
                                    .active_player()
                                    .stage
                                    .stage
                                    .get(idx)
                                    .copied()
                                    .filter(|&cid| cid >= 0)
                            })
                            .collect();
                        if waited.len() < usize::from(count) {
                            return Err(
                                "Play-time cost payment needs more members than were selected"
                                    .to_string(),
                            );
                        }
                        for &cid in &waited {
                            game_state.set_orientation(cid, "wait");
                        }
                        // Q350: the payment just WAITED these members, and the
                        // baton price computed below must see them as waited
                        // sources — e.g. 南ことり's granted baton discount
                        // (コスト+1) only registers for waited members during
                        // the constant pass. Without this recalculation the
                        // just-waited source carries no grant entry yet and
                        // the play is charged the ordinary discount
                        // (13 − 2 − 4 = 11 where the ruling says
                        // 13 − 2 − (4 + 1) = 6).
                        log::debug!(
                            "[Q350] play-time payment waited {:?}; recalculating constants \
                             so baton grants see the new orientations",
                            waited
                        );
                        game_state.recalculate_constants();
                        Self::apply_play_time_cost_reduction(
                            game_state,
                            &player_id,
                            card_id,
                            amount,
                            &format!("waited {} member(s)", waited.len()),
                        );
                    }
                    None => {
                        if let Some((chars, set_value)) = alt_cost.clone() {
                            // Play-time alternative cost: discard one named member
                            // per slot from hand, set cost to the ability's value.
                            let n = chars.len();
                            if !Self::discard_play_time_alt_cost(
                                game_state,
                                &player_id,
                                card_id,
                                &chars,
                            ) {
                                return Err(
                                    "Required hand cards for play-time alternative cost not found"
                                        .to_string(),
                                );
                            }
                            game_state.mods.apply_stat_modifier(
                                crate::core::game_modifiers::StatChannel::Cost,
                                card_id,
                                crate::core::game_modifiers::Modifier::Set(set_value),
                            );
                            game_state.record_ability_application(
                                card_id,
                                "Play-time alternative cost".to_string(),
                                "cost_set",
                                card_id,
                                None,
                                set_value,
                            );
                            game_state.push_rule_log_fmt(format_args!(
                                "{} uses play-time alternative cost: discarded {n} members, cost set to {set_value}",
                                player_id
                            ));
                        }
                    }
                }
            }
            // One exit for "the play may continue": clear both answer slots so
            // the next play starts from a clean state.
            game_state.play_time_cost_reduction_accepted = None;
            game_state.play_time_cost_selection = None;
            return Ok(None);
        }

        // First entry: offer the optional choice if a play-time reduction exists
        // AND its payment can actually be made. Offering a discount the player
        // cannot pay for would be a lie the resume path then has to refuse.
        let affordable = match plan {
            Some(PlayTimeReduction::ShuffleWaitroom { .. }) => true,
            Some(PlayTimeReduction::WaitStage {
                count,
                distinct_name,
                ref group,
                ..
            }) => {
                Self::wait_stage_payment_candidates(game_state, distinct_name, group.as_deref())
                    .len()
                    >= usize::from(count)
            }
            None => false,
        };
        if affordable {
            let play = crate::game_state::PlayTimeCostPlay {
                card_id,
                area,
                use_baton_touch,
                card_indices: card_indices.map(|idx| idx.to_vec()),
            };
            game_state.ability_queue.pause_for_choice(
                crate::ability::types::Choice::SelectTarget {
                    target: "play_time_cost_reduction".into(),
                    options: Some(vec!["No".to_string(), "Yes".to_string()]),
                    allow_skip: true,
                    description: "Use this card's play-time cost reduction?".to_string(),
                    description_en: Some("Use this card's play-time cost reduction?".to_string()),
                    description_ja: Some(
                        "このカードのプレイ時コスト軽減を使用しますか？".to_string(),
                    ),
                },
            );
            return Ok(Some(play));
        }
        if let Some((chars, set_value)) = alt_cost {
            if Self::has_play_time_alt_cost_hand_cards(game_state, card_id, &chars) {
                let base = game_state
                    .card_database
                    .get_card(card_id)
                    .and_then(|c| c.cost)
                    .unwrap_or(0);
                let n = chars.len();
                let play = crate::game_state::PlayTimeCostPlay {
                    card_id,
                    area,
                    use_baton_touch,
                    card_indices: card_indices.map(|idx| idx.to_vec()),
                };
                game_state.ability_queue.pause_for_choice(
                    crate::ability::types::Choice::SelectTarget {
                        target: "play_time_cost_reduction".into(),
                        options: Some(vec![
                            format!("{base}で出す"),
                            format!("{set_value}で出す(手札{n}枚)"),
                        ]),
                        allow_skip: true,
                        description: "プレイ時コスト軽減を使用しますか？".to_string(),
                        description_en: Some(format!(
                            "Discard {n} named members to set cost to {set_value}?"
                        )),
                        description_ja: Some(format!(
                            "手札から指定のメンバー{n}枚を捨ててコスト{set_value}にしますか？"
                        )),
                    },
                );
                return Ok(Some(play));
            }
        }

        Ok(None)
    }

    /// What a play-time cost reduction asks the player to PAY.
    ///
    /// The corpus has two shapes and they pay differently, so the hook branches
    /// on the plan instead of assuming one payment:
    /// * `ShuffleWaitroom` — 「自分の控え室にあるすべてのメンバーカードを
    ///   シャッフルし、デッキの下に置いてもよい」 (`PL!N-bp7-011`);
    /// * `WaitStage` — 「自分のステージにいる名前の異なる『Printemps』の
    ///   メンバーを2人ウェイトにしてもよい」 (`PL!-pb2-012`).
    ///
    /// Before this existed the reduction was not merely unreachable, it was
    /// **unearnable**: `is_play_time_cost` kept it out of the constant pass and
    /// nothing else ever applied it (docs/FINDINGS.md PLT).
    /// The play-time cost reduction `card_id` prints, if any.
    ///
    /// The parser stamps `play_time_cost` and `play_time_payment` on the
    /// modify_cost effect; the constant pass excludes the same marker, so the
    /// two halves cannot disagree about which cards this mechanic owns.
    fn play_time_reduction_plan(
        game_state: &GameState,
        card_id: i16,
    ) -> Option<PlayTimeReduction> {
        use crate::ability::enums::ActionType;
        use crate::card::DistinctInfo;
        let card = game_state.card_database.get_card(card_id)?;
        card.resolved_abilities().find_map(|ab| {
            if !ab.has_trigger(crate::triggers::TriggerKind::Constant) {
                return None;
            }
            let effect = ab.effect.as_ref()?;
            if effect.action != ActionType::ModifyCost
                || effect.operation_typed() != Some(crate::card::Operation::Subtract)
                || effect.filter().play_time_cost.as_deref() != Some("reduction")
            {
                return None;
            }
            // 「コストは2減る」 — the AMOUNT is `value`, not `count` (which is
            // the number of members to wait on the pb2-012 shape).
            let amount = effect.filter().value.map(|v| v.cast_signed())?;
            match effect.filter().play_time_payment.as_deref()? {
                "shuffle_waitroom" => Some(PlayTimeReduction::ShuffleWaitroom { amount }),
                "wait_stage" => {
                    let cond = effect.condition.as_ref()?;
                    let count = cond.get_count()?;
                    if count == 0 {
                        return None;
                    }
                    let distinct_name = matches!(
                        cond.get_distinct(),
                        Some(DistinctInfo::String(s)) if s.as_str() == "card_name"
                    );
                    let group = cond
                        .get_group_names()
                        .and_then(|groups| groups.first().cloned());
                    Some(PlayTimeReduction::WaitStage {
                        amount,
                        count,
                        distinct_name,
                        group,
                    })
                }
                _ => None,
            }
        })
    }

    /// Stage slots that may be spent on a `WaitStage` payment.
    ///
    /// Returned as SLOT INDICES into `player.stage.stage`, because that is what
    /// a `zone: "stage"` `SelectCard` answer carries back. When the payment is
    /// 「名前の異なる」 the pool is de-duplicated by card name — one slot per
    /// name — which makes "pick 2" mean "pick 2 different names" without the
    /// engine having to reject a same-name pair after the fact.
    fn wait_stage_payment_candidates(
        game_state: &GameState,
        distinct_name: bool,
        group: Option<&str>,
    ) -> Vec<usize> {
        let player = game_state.active_player();
        let mut seen_names: Vec<String> = Vec::new();
        let mut out: Vec<usize> = Vec::new();
        for (slot, &cid) in player.stage.stage.iter().enumerate() {
            if cid < 0 {
                continue;
            }
            let Some(card) = game_state.card_database.get_card(cid) else {
                continue;
            };
            if !card.is_member() {
                continue;
            }
            if group.is_some()
                && !crate::ability::util::card_matches_group_str(
                    &game_state.card_database,
                    cid,
                    group,
                )
            {
                continue;
            }
            if distinct_name {
                let name = card.name.to_string();
                if seen_names.contains(&name) {
                    continue;
                }
                seen_names.push(name);
            }
            out.push(slot);
        }
        out
    }

    /// Apply the accepted reduction and record it once, so the log and the
    /// ability-application ledger cannot describe two different amounts.
    fn apply_play_time_cost_reduction(
        game_state: &mut GameState,
        player_id: &str,
        card_id: i16,
        amount: i8,
        payment: &str,
    ) {
        let base = game_state
            .card_database
            .get_card(card_id)
            .and_then(|c| c.cost)
            .unwrap_or(0);
        let new_cost = i16::try_from(i32::from(base) - i32::from(amount)).unwrap_or(0);
        game_state.mods.apply_stat_modifier(
            crate::core::game_modifiers::StatChannel::Cost,
            card_id,
            crate::core::game_modifiers::Modifier::Set(new_cost),
        );
        game_state.record_ability_application(
            card_id,
            "Play-time cost reduction".to_string(),
            "cost_set",
            card_id,
            None,
            new_cost,
        );
        game_state.push_rule_log_fmt(format_args!(
            "{} uses play-time cost reduction: {} cost reduced by {} ({})",
            player_id, card_id, amount, payment
        ));
    }

    /// Detect a generic play-time alternative cost on `card_id`:
    /// 「プレイに際し、<hand discard>。そうしたとき、このカードのコストはNになる。」
    ///
    /// The parser stamps `play_time_cost = "alternate_cost"` on the effect;
    /// this reads the required character names and set-cost value.
    fn play_time_alt_cost_chars(
        game_state: &GameState,
        card_id: i16,
    ) -> Option<(Vec<String>, i16)> {
        use crate::ability::enums::ActionType;
        let card = game_state.card_database.get_card(card_id)?;
        for ab in card.resolved_abilities() {
            if !ab.has_trigger(crate::triggers::TriggerKind::Constant) {
                continue;
            }
            let effect = ab.effect.as_ref()?;
            if effect.action != ActionType::ModifyCost
                || effect.filter().play_time_cost.as_deref() != Some("alternate_cost")
            {
                continue;
            }
            let Some(value) = effect.filter().value.map(i16::from) else {
                continue;
            };
            if let Some(chars) = effect.filter().characters.as_deref() {
                if !chars.is_empty() {
                    return Some((chars.to_vec(), value));
                }
            }
        }
        None
    }

    #[inline]
    fn normalize_member_name(s: &str) -> String {
        s.replace([' ', '　'], "")
    }

    fn has_play_time_alt_cost_hand_cards(
        game_state: &GameState,
        card_id: i16,
        chars: &[String],
    ) -> bool {
        let hand_ids = &game_state.active_player().hand.cards;
        Self::can_assign_hand_for_alt_cost(game_state, hand_ids, chars, Some(card_id))
    }

    fn can_assign_hand_for_alt_cost(
        game_state: &GameState,
        hand_ids: &[i16],
        chars: &[String],
        exclude_id: Option<i16>,
    ) -> bool {
        Self::build_alt_cost_candidates(game_state, hand_ids, chars, exclude_id)
            .map(|c| Self::has_distinct_assignment_k(&c))
            .unwrap_or(false)
    }

    fn build_alt_cost_candidates(
        game_state: &GameState,
        hand_ids: &[i16],
        chars: &[String],
        exclude_id: Option<i16>,
    ) -> Option<Vec<Vec<i16>>> {
        let mut out: Vec<Vec<i16>> = vec![Vec::new(); chars.len()];
        for (i, name) in chars.iter().enumerate() {
            let needle = Self::normalize_member_name(name);
            for &cid in hand_ids {
                if Some(cid) == exclude_id {
                    continue;
                }
                if game_state.card_database.get_card(cid).is_some_and(|c| {
                    c.is_member() && Self::normalize_member_name(&c.name).contains(&needle)
                }) {
                    out[i].push(cid);
                }
            }
            if out[i].is_empty() {
                return None;
            }
        }
        Some(out)
    }

    /// Backtracking distinct assignment over k slots (k = number of required
    /// characters; small, so plain recursion is fine).
    fn has_distinct_assignment_k(cands: &[Vec<i16>]) -> bool {
        Self::find_distinct_assignment_k(cands).is_some()
    }

    fn find_distinct_assignment_k(cands: &[Vec<i16>]) -> Option<Vec<i16>> {
        fn backtrack(cands: &[Vec<i16>], used: &mut Vec<i16>, acc: &mut Vec<i16>) -> bool {
            if cands.is_empty() {
                return true;
            }
            for &cid in &cands[0] {
                if used.contains(&cid) {
                    continue;
                }
                used.push(cid);
                acc.push(cid);
                if backtrack(&cands[1..], used, acc) {
                    return true;
                }
                acc.pop();
                used.pop();
            }
            false
        }
        let mut used = Vec::new();
        let mut acc = Vec::new();
        if backtrack(cands, &mut used, &mut acc) {
            Some(acc)
        } else {
            None
        }
    }

    fn discard_play_time_alt_cost(
        game_state: &mut GameState,
        player_id: &str,
        played_card_id: i16,
        chars: &[String],
    ) -> bool {
        let hand = if player_id == game_state.player1.id {
            &game_state.player1.hand.cards
        } else {
            &game_state.player2.hand.cards
        };
        let cands =
            match Self::build_alt_cost_candidates(game_state, hand, chars, Some(played_card_id)) {
                Some(c) => c,
                None => return false,
            };
        let to_discard = match Self::find_distinct_assignment_k(&cands) {
            Some(a) => a,
            None => return false,
        };
        // Remove from hand first, collect events, then push movements without double borrow
        let mut removed: Vec<i16> = Vec::new();
        {
            let player = if player_id == game_state.player1.id {
                &mut game_state.player1
            } else {
                &mut game_state.player2
            };
            for &cid in &to_discard {
                if let Some(pos) = player.hand.cards.iter().position(|&c| c == cid) {
                    player.hand.remove_at(pos);
                    player.waitroom.add_card(cid);
                    removed.push(cid);
                }
            }
        }
        for cid in removed {
            game_state.push_movement_event_typed(
                cid,
                crate::types::ZoneId::Hand,
                crate::types::ZoneId::Waitroom,
                None,
                player_id,
                false,
            );
        }
        true
    }

    /// Shuffle all member cards in the player's waitroom to the bottom of the deck.
    fn shuffle_waitroom_members_to_deck_bottom(game_state: &mut GameState, player_id: &str) {
        let mut members: Vec<i16> = Vec::new();
        let mut remaining: Vec<i16> = Vec::new();
        {
            let player = if player_id == game_state.player1.id {
                &game_state.player1
            } else {
                &game_state.player2
            };
            for &cid in &player.waitroom.cards {
                if game_state
                    .card_database
                    .get_card(cid)
                    .is_some_and(|c| c.is_member())
                {
                    members.push(cid);
                } else {
                    remaining.push(cid);
                }
            }
        }
        crate::rng::shuffle_slice(&mut members);
        let player = if player_id == game_state.player1.id {
            &mut game_state.player1
        } else {
            &mut game_state.player2
        };
        player.waitroom.replace_cards(remaining.into());
        // Shuffled member cards go to the deck bottom so they don't interfere
        // with the top-of-deck draw.
        player.main_deck.add_cards(members);
    }

    pub fn setup_initial_energy(game_state: &mut GameState) {
        for _ in 0..3 {
            if let Some(card_id) = game_state.player1.energy_deck.draw() {
                if let Err(e) = game_state
                    .player1
                    .energy_zone
                    .add_card(card_id, &game_state.card_database)
                {
                    log::error!(
                        "[SETUP] p1 energy deck held non-energy card {card_id}: {e} - moved to waitroom"
                    );
                    game_state.player1.waitroom.add_card(card_id);
                }
            }
            if let Some(card_id) = game_state.player2.energy_deck.draw() {
                if let Err(e) = game_state
                    .player2
                    .energy_zone
                    .add_card(card_id, &game_state.card_database)
                {
                    log::error!(
                        "[SETUP] p2 energy deck held non-energy card {card_id}: {e} - moved to waitroom"
                    );
                    game_state.player2.waitroom.add_card(card_id);
                }
            }
        }
    }

    pub(crate) fn handle_rps_choice_p1(
        game_state: &mut GameState,
        choice: u8,
    ) -> Result<(), String> {
        game_state.player1_rps_choice = Some(choice);
        Self::resolve_rps_if_both_chosen(game_state)
    }
    pub(crate) fn handle_rps_choice_p2(
        game_state: &mut GameState,
        choice: u8,
    ) -> Result<(), String> {
        game_state.player2_rps_choice = Some(choice);
        Self::resolve_rps_if_both_chosen(game_state)
    }

    fn rps_choice_name(choice: u8) -> &'static str {
        match choice {
            0 => "グー",
            1 => "パー",
            2 => "チョキ",
            _ => "?",
        }
    }

    fn push_rps_log(game_state: &mut GameState, p1: u8, p2: u8, winner_str: &str) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        let p1_name = Self::rps_choice_name(p1);
        let p2_name = Self::rps_choice_name(p2);
        let text = format!("P1: {} vs P2: {} → {}", p1_name, p2_name, winner_str);
        game_state.push_rule_log(text.clone());
        game_state.push_structured_log(LogEntry {
            text,
            turn: game_state.turn_number,
            player_label: "SYSTEM".into(),
            source_card_id: None,
            source_card_name: None,
            category: "rps".into(),
            metadata: Some(crate::core::types::LogMetadata::RpsResult {
                p1_choice: Self::rps_choice_name(p1).to_string(),
                p2_choice: Self::rps_choice_name(p2).to_string(),
                p1_value: p1,
                p2_value: p2,
                winner: winner_str.to_string(),
            }),
        });
    }

    fn resolve_rps_if_both_chosen(game_state: &mut GameState) -> Result<(), String> {
        let p1_choice = match game_state.player1_rps_choice {
            Some(c) => c,
            None => return Ok(()),
        };
        let p2_choice = match game_state.player2_rps_choice {
            Some(c) => c,
            None => return Ok(()),
        };

        let rps_winner = match (p1_choice, p2_choice) {
            (0, 2) | (1, 0) | (2, 1) => {
                Self::push_rps_log(game_state, p1_choice, p2_choice, "P1の勝利");
                1
            }
            (2, 0) | (0, 1) | (1, 2) => {
                Self::push_rps_log(game_state, p1_choice, p2_choice, "P2の勝利");
                2
            }
            _ => {
                Self::push_rps_log(game_state, p1_choice, p2_choice, "引き分け　再選択");
                game_state.player1_rps_choice = None;
                game_state.player2_rps_choice = None;
                return Ok(());
            }
        };
        game_state.rps_winner = Some(rps_winner);
        game_state.current_phase = Phase::ChooseFirstAttacker;
        Ok(())
    }
}
