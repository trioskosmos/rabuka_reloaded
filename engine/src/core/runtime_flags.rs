
use crate::compat::atomic::AtomicBool;
use core::sync::atomic::Ordering;

#[cfg(not(feature = "no_std"))]
thread_local! {
    /// Per-thread quiet depth counter for speculative bot search (e.g. `v15`
    /// running inside the Web UI server). Suppresses action display formatting
    /// and rule/structured logging on the searching thread only, without
    /// affecting real game turns or concurrent web requests.
    static SEARCH_QUIET_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };

    /// Trace-v2 hook for direct `GameState` recompute calls. When
    /// `RABUKA_TRACE_DIR` is set, `TestGame::new` installs a callback here so
    /// direct recomputes on `GameState` (no `A` op) emit verifiable transitions
    /// for the C replayer instead of being swallowed as fixture `SYNC`.
    /// `phase` is `"recalc_enter"` / `"recalc_exit"` from
    /// `recalculate_constants()` or `"recalc_sz_enter"` / `"recalc_sz_exit"`
    /// from `evaluate_success_zone_constant_abilities()` — the two clear
    /// different modifier maps, so the trace distinguishes them as `R recalc`
    /// vs `R recalc_sz`. Unset = one `Cell` read per recompute, zero behaviour
    /// change.
    pub static TRACE_RECOMPUTE_HOOK:
        std::cell::RefCell<Option<fn(&crate::core::game_state::GameState, &'static str)>> =
        const { std::cell::RefCell::new(None) };

    /// Trace-v3 ability-coverage hook. Fires once when
    /// `process_current_ability` actually starts an ability resolution (after
    /// the invalidated-ability skip). The trace helper records a `# RESOLVE`
    /// comment line so the coverage manifest maps every executed ability,
    /// including ones triggered inside an `A pass` / phase transition where
    /// `activating_card` was unset at the action boundary. Unset = one
    /// `RefCell` check, zero behaviour change.
    pub static TRACE_RESOLVE_HOOK:
        std::cell::RefCell<Option<fn(&str, Option<i16>, usize, &'static str)>> =
        const { std::cell::RefCell::new(None) };

    /// Trace-v3 direct-fixture-op hooks. Tests often call
    /// `GameState::trigger_auto_ability` / `process_pending_auto_abilities`
    /// directly instead of through a `TestGame` wrapper; without a trace op
    /// the resulting pending prompt was only present in a `SYNC` snapshot and
    /// C could not replay the answer (the 411 PARTIAL traces). Enter emits
    /// pre-state `SYNC` + `A <op>`; leave emits the post-state `S` block, only
    /// when no traced action is already in flight.
    pub static TRACE_DIRECT_ENTER_HOOK:
        std::cell::RefCell<Option<fn(&crate::core::game_state::GameState, &str)>> =
        const { std::cell::RefCell::new(None) };
    pub static TRACE_DIRECT_LEAVE_HOOK:
        std::cell::RefCell<Option<fn(&crate::core::game_state::GameState)>> =
        const { std::cell::RefCell::new(None) };

    /// Depth of an untraced public engine action (direct test calls to
    /// TurnEngine::*/trigger scans). Direct fixture hooks stay silent inside
    /// this scope; without it a `process_pending` called halfway through an
    /// untraced TurnEngine action emitted a partial `A` op that C could not
    /// reproduce (false DIVERGED). Trace-only: no engine behavior changes.
    static ENGINE_ACTION_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Trace-only RAII marker for a public engine action entry point.
pub struct EngineActionGuard;

impl EngineActionGuard {
    #[inline]
    pub fn enter() -> Self {
        #[cfg(not(feature = "no_std"))]
        ENGINE_ACTION_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
        Self
    }
}

impl Drop for EngineActionGuard {
    #[inline]
    fn drop(&mut self) {
        #[cfg(not(feature = "no_std"))]
        ENGINE_ACTION_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

#[inline]
pub fn in_engine_action() -> bool {
    #[cfg(not(feature = "no_std"))]
    {
        ENGINE_ACTION_DEPTH.with(|d| d.get() > 0)
    }
    #[cfg(feature = "no_std")]
    {
        false
    }
}

/// Fire the Trace-v2 recompute hook (no-op outside trace mode).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_recompute(state: &crate::core::game_state::GameState, phase: &'static str) {
    TRACE_RECOMPUTE_HOOK.with(|h| {
        if let Some(cb) = *h.borrow() {
            cb(state, phase);
        }
    });
}
#[cfg(feature = "no_std")]
#[inline]
pub fn trace_recompute(_state: &crate::core::game_state::GameState, _phase: &'static str) {}

/// Fire the Trace-v3 ability-coverage hook (no-op outside trace mode).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_resolve(
    card_no: &str,
    card_id: Option<i16>,
    ability_index: usize,
    trigger: &'static str,
) {
    TRACE_RESOLVE_HOOK.with(|h| {
        if let Some(cb) = *h.borrow() {
            cb(card_no, card_id, ability_index, trigger);
        }
    });
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_resolve(_card_no: &str, _card_id: Option<i16>, _ability_index: usize, _trigger: &'static str) {}

/// Resolve a card id to its `card_no` only when the trace hook is installed,
/// then fire the ability-coverage hook (constant-ability scan path).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_resolve_card(
    db: &crate::card::CardDatabase,
    card_id: i16,
    ability_index: usize,
    trigger: &'static str,
) {
    TRACE_RESOLVE_HOOK.with(|h| {
        if let Some(cb) = *h.borrow() {
            if let Some(card) = db.get_card(card_id) {
                cb(&card.card_no, Some(card_id), ability_index, trigger);
            }
        }
    });
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_resolve_card(
    _db: &crate::card::CardDatabase,
    _card_id: i16,
    _ability_index: usize,
    _trigger: &'static str,
) {}

/// Emit the pre-state + `A <op>` line for a direct fixture call (no-op outside
/// trace mode or while a traced action is already in flight).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_enter(state: &crate::core::game_state::GameState, op: &str) {
    TRACE_DIRECT_ENTER_HOOK.with(|h| {
        if let Some(cb) = *h.borrow() {
            cb(state, op);
        }
    });
}
#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_enter(_state: &crate::core::game_state::GameState, _op: &str) {}

/// Emit the post-state `S` block for an active direct fixture op.
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_leave(state: &crate::core::game_state::GameState) {
    TRACE_DIRECT_LEAVE_HOOK.with(|h| {
        if let Some(cb) = *h.borrow() {
            cb(state);
        }
    });
}
#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_leave(_state: &crate::core::game_state::GameState) {}

#[cfg(not(feature = "no_std"))]
fn append_id_hint(state: &crate::core::game_state::GameState, maps: &mut Vec<(i16, String)>, id: i16) {
    if id < 0 || maps.iter().any(|(seen, _)| *seen == id) {
        return;
    }
    if let Some(card) = state.card_database.get_card(id) {
        maps.push((id, card.card_no.to_string()));
    }
}

#[cfg(not(feature = "no_std"))]
fn format_id_hints(maps: &[(i16, String)]) -> String {
    if maps.is_empty() {
        return String::new();
    }
    let mut out = String::from(" maps=");
    for (i, (id, no)) in maps.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&id.to_string());
        out.push(':');
        out.push_str(no);
    }
    out
}

/// Emit `A trigger_auto_idx ...` around a direct
/// `GameState::trigger_auto_ability` enqueue (no-op outside trace mode).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_trigger_enter(
    state: &crate::core::game_state::GameState,
    cid: i16,
    ability_index: usize,
    trigger: &'static str,
    player_id: &str,
    moved: &[i16],
    member_id: Option<i16>,
) {
    let active = TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some());
    if !active {
        return;
    }
    let seat = crate::core::player::Seat::from_label(player_id)
        .map_or(0i32, |s| s.index() as i32);
    let mut moved_s = String::new();
    if moved.is_empty() {
        moved_s.push('-');
    } else {
        for (i, id) in moved.iter().enumerate() {
            if i > 0 {
                moved_s.push(',');
            }
            moved_s.push_str(&id.to_string());
        }
    }
    let mut hints: Vec<(i16, String)> = Vec::new();
    append_id_hint(state, &mut hints, cid);
    for id in moved {
        append_id_hint(state, &mut hints, *id);
    }
    if let Some(id) = member_id {
        append_id_hint(state, &mut hints, id);
    }
    if let Some(id) = state.activating_card {
        append_id_hint(state, &mut hints, id);
    }
    let mut appeared_s = String::new();
    for &id in state.recently_appeared_cards.iter().filter(|&&id| id >= 0) {
        if !appeared_s.is_empty() {
            appeared_s.push(',');
        }
        appeared_s.push_str(&id.to_string());
        append_id_hint(state, &mut hints, id);
    }
    let appeared_tok = if appeared_s.is_empty() {
        String::new()
    } else {
        format!(" ap={}", appeared_s)
    };
    let op = format!(
        "trigger_auto_idx {} {} {} {} {} {} {}{}{}",
        cid,
        ability_index,
        seat,
        trigger,
        moved_s,
        member_id.unwrap_or(-1),
        state.activating_card.unwrap_or(-1),
        format_id_hints(&hints),
        appeared_tok,
    );
    trace_direct_enter(state, &op);
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_trigger_enter(
    _state: &crate::core::game_state::GameState,
    _cid: i16,
    _ability_index: usize,
    _trigger: &'static str,
    _player_id: &str,
    _moved: &[i16],
    _member_id: Option<i16>,
) {}

/// Emit `A process_pending <seat> <activating_card>` around a direct
/// `GameState::process_pending_auto_abilities` call.
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_process_enter(state: &crate::core::game_state::GameState, raw_player_id: &str) {
    let active = TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some());
    if !active {
        return;
    }
    let seat = match raw_player_id {
        "p2" | "player2" => 1i32,
        _ => 0i32,
    };
    let mut hints: Vec<(i16, String)> = Vec::new();
    if let Some(id) = state.activating_card {
        append_id_hint(state, &mut hints, id);
    }
    let op = format!(
        "process_pending {} {}{}",
        seat,
        state.activating_card.unwrap_or(-1),
        format_id_hints(&hints),
    );
    trace_direct_enter(state, &op);
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_process_enter(
    _state: &crate::core::game_state::GameState,
    _raw_player_id: &str,
) {}

/// RAII guard emitting the post-state `S` block for a traced direct main-phase
/// action. Only constructed when `trace_direct_main_action_enter` actually
/// emitted an `A` op, so suppressed calls are no-ops on drop.
///
/// Holds a raw pointer rather than a `&GameState` borrow so the action body
/// can keep its `&mut GameState` (the borrow checker cannot prove a Drop
/// guard's borrow ends before the function returns).
pub struct DirectMainActionGuard {
    state: *const crate::core::game_state::GameState,
}

impl Drop for DirectMainActionGuard {
    fn drop(&mut self) {
        // SAFETY: built from the live `game_state: &GameState` argument at the
        // top of `execute_main_phase_action_with_ability_index`; that borrow is
        // valid for the whole call and this guard drops before it returns.
        unsafe { trace_direct_leave(&*self.state); }
    }
}

/// Emit `A <op>` around a direct `TurnEngine::execute_main_phase_action*`
/// call (P3 step 1: close the untraced-direct-call blind spot that left 221
/// PARTIAL traces with 429 prompt-blocked steps). Tests frequently call
/// `TurnEngine` directly instead of `TestGame`'s action wrappers; without this
/// hook the pending choice created by such a call only appeared in a `SYNC`
/// snapshot, which C cannot turn into a live queue/resolver/choice — so the
/// following `A select` / `A resume` was counted as blocked. Emitting the
/// shared-action op lets C derive the same paused state through its own engine.
///
/// Returns `None` outside trace mode, while a traced action is already in
/// flight (`EngineActionGuard` / `since_action`), or for action shapes the C
/// replayer does not execute. Suppressed calls keep the old `SYNC` behaviour.
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_main_action_enter(
    state: &crate::core::game_state::GameState,
    action: &crate::game_setup::ActionType,
    card_id: Option<i16>,
    card_indices: Option<&[usize]>,
    stage_area: Option<crate::core::zones::MemberArea>,
    use_baton_touch: Option<bool>,
    ability_index: Option<usize>,
) -> Option<DirectMainActionGuard> {
    if !TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some()) {
        return None;
    }
    use crate::game_setup::ActionType;
    // C's replayer resolves a traced Rust card id through `maps=rid:card_no`.
    // A direct call naming an id absent from the card database (e.g. the bot's
    // intentional 32000 "card not in hand" refusal probe) has no executable C
    // counterpart, so leave the old SYNC-only behaviour for that call instead
    // of emitting an unresolvable `A` op that would be counted as a skip.
    if let Some(id) = card_id {
        if state.card_database.get_card(id).is_none() {
            return None;
        }
    }
    let seat = state.active_player_index();
    let mut hints: Vec<(i16, String)> = Vec::new();
    if let Some(id) = card_id {
        append_id_hint(state, &mut hints, id);
    }
    let cid = card_id.map_or(-1, |id| id as i32);
    let suffix = format_id_hints(&hints);
    let op = match action {
        ActionType::UseAbility => match ability_index {
            Some(idx) => format!("activate_idx {} {} {}{}", cid, idx, seat, suffix),
            None => format!("activate {} {}{}", cid, seat, suffix),
        },
        ActionType::SetLiveCard => format!("setlive {} {}{}", cid, seat, suffix),
        ActionType::Pass => format!("pass {}{}", seat, suffix),
        ActionType::PlayMemberToStage => match (card_indices, stage_area) {
            (Some(ci), Some(area)) if ci.len() == 2 => format!(
                "play_double {} {} {} {} {}{}",
                cid, ci[0], ci[1], area.to_index(), seat, suffix
            ),
            (None, Some(area)) if use_baton_touch == Some(false) => format!(
                "play_nb {} {} {}{}",
                cid,
                area.to_index(),
                seat,
                suffix
            ),
            (None, Some(area)) => format!("play {} {} {}{}", cid, area.to_index(), seat, suffix),
            _ => return None,
        },
        _ => return None,
    };
    trace_direct_enter(state, &op);
    Some(DirectMainActionGuard { state })
}

/// Emit `A resume <card_id_or_-> <indices_csv_or_->` around a direct
/// `TurnEngine::resume_with_choice` call (closes mid-prompt SYNC PARTIALs).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_resume_enter(
    state: &crate::core::game_state::GameState,
    card_id: Option<i16>,
    card_indices: Option<&[usize]>,
) -> Option<DirectMainActionGuard> {
    if !TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some()) {
        return None;
    }
    let sel = card_id.map_or_else(|| "-".to_string(), |v| v.to_string());
    let csv = match card_indices {
        Some(ix) if !ix.is_empty() => ix.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","),
        _ => "-".to_string(),
    };
    let op = format!("resume {} {}", sel, csv);
    trace_direct_enter(state, &op);
    Some(DirectMainActionGuard { state })
}

/// Emit `A move_live_success <p1_won> <p2_won>` around a direct
/// `TurnEngine::move_live_to_success_and_handle_wins` call.
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_move_live_success_enter(
    state: &crate::core::game_state::GameState,
    player1_won: bool,
    player2_won: bool,
) -> Option<DirectMainActionGuard> {
    if !TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some()) {
        return None;
    }
    let op = format!("move_live_success {} {}", player1_won as u8, player2_won as u8);
    trace_direct_enter(state, &op);
    Some(DirectMainActionGuard { state })
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_resume_enter(
    _state: &crate::core::game_state::GameState,
    _card_id: Option<i16>,
    _card_indices: Option<&[usize]>,
) -> Option<DirectMainActionGuard> {
    None
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_move_live_success_enter(
    _state: &crate::core::game_state::GameState,
    _player1_won: bool,
    _player2_won: bool,
) -> Option<DirectMainActionGuard> {
    None
}

/// Emit `A <op_name> [<seat>]` around a direct trigger-scan or check_timing
/// call (closes PARTIAL prompt-blocked traces and SETUP_ONLY direct-scan tests).
/// Suppressed outside trace mode or while another engine action is in flight.
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_scan_enter(
    state: &crate::core::game_state::GameState,
    op_name: &str,
    player_id: Option<&str>,
) -> Option<DirectMainActionGuard> {
    if !TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some()) {
        return None;
    }
    let op = match player_id {
        Some(pid) => {
            let seat = if pid == state.player2.id || pid == "p2" || pid == "player2" {
                1
            } else {
                0
            };
            format!("{} {}", op_name, seat)
        }
        None => op_name.to_string(),
    };
    trace_direct_enter(state, &op);
    Some(DirectMainActionGuard { state })
}

/// Emit `A record_boundary <action_ordinal>` around a direct
/// `GameState::record_action_boundary` call (Rule 12-1 loop protocol).
#[inline]
#[cfg(not(feature = "no_std"))]
pub fn trace_direct_boundary_enter(
    state: &crate::core::game_state::GameState,
    action_ordinal: u8,
) -> Option<DirectMainActionGuard> {
    if !TRACE_DIRECT_ENTER_HOOK.with(|h| h.borrow().is_some()) {
        return None;
    }
    trace_direct_enter(state, &format!("record_boundary {}", action_ordinal));
    Some(DirectMainActionGuard { state })
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_boundary_enter(
    _state: &crate::core::game_state::GameState,
    _action_ordinal: u8,
) -> Option<DirectMainActionGuard> {
    None
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_scan_enter(
    _state: &crate::core::game_state::GameState,
    _op_name: &str,
    _player_id: Option<&str>,
) -> Option<DirectMainActionGuard> {
    None
}

#[cfg(feature = "no_std")]
#[inline]
pub fn trace_direct_main_action_enter(
    _state: &crate::core::game_state::GameState,
    _action: &crate::game_setup::ActionType,
    _card_id: Option<i16>,
    _card_indices: Option<&[usize]>,
    _stage_area: Option<crate::core::zones::MemberArea>,
    _use_baton_touch: Option<bool>,
    _ability_index: Option<usize>,
) -> Option<DirectMainActionGuard> {
    None
}

/// RAII guard that suppresses action-display formatting and engine logging on
/// the current thread while a bot runs internal lookahead simulations.
pub struct SearchQuietGuard(());

impl SearchQuietGuard {
    #[inline]
    pub fn enter() -> Self {
        #[cfg(not(feature = "no_std"))]
        SEARCH_QUIET_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
        Self(())
    }
}

impl Drop for SearchQuietGuard {
    #[inline]
    fn drop(&mut self) {
        #[cfg(not(feature = "no_std"))]
        SEARCH_QUIET_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// True while the current thread is inside speculative bot search.
///
/// Bookkeeping that exists only for real-game rules (Rule 12-1 loop detection,
/// display formatting, rule logs) can skip work when this is set: those states
/// are discarded by the search and nothing under `bot/` reads them.
#[inline]
pub fn is_search_quiet() -> bool {
    #[cfg(not(feature = "no_std"))]
    {
        SEARCH_QUIET_DEPTH.with(|d| d.get() > 0)
    }
    #[cfg(feature = "no_std")]
    {
        false
    }
}

static ACTION_DISPLAY: AtomicBool = AtomicBool::new(true);

pub fn set_action_display(enabled: bool) {
    ACTION_DISPLAY.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn action_display_enabled() -> bool {
    #[cfg(feature = "headless")]
    {
        false
    }
    #[cfg(not(feature = "headless"))]
    {
        ACTION_DISPLAY.load(Ordering::Relaxed) && !is_search_quiet()
    }
}

static LOGGING: AtomicBool = AtomicBool::new(true);

pub fn set_logging_enabled(enabled: bool) {
    LOGGING.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn logging_enabled() -> bool {
    #[cfg(feature = "headless")]
    {
        false
    }
    #[cfg(not(feature = "headless"))]
    {
        LOGGING.load(Ordering::Relaxed) && !is_search_quiet()
    }
}

/// True when UI performance-review data (`ability_applications`,
/// `considered_abilities`, `Breakdown` detail entries, `triggered_abilities`)
/// should be captured. False in `--features headless`, training mode, and
/// inside `SearchQuietGuard`.
#[inline]
pub fn review_capture_enabled() -> bool {
    action_display_enabled() || logging_enabled()
}

pub fn set_training_mode(enabled: bool) {
    set_action_display(!enabled);
    set_logging_enabled(!enabled);
}

#[cfg(not(feature = "no_std"))]
static AB_OVERRIDE: std::sync::Mutex<Option<(&'static str, bool)>> = std::sync::Mutex::new(None);

#[cfg(not(feature = "no_std"))]
pub fn set_ab_flag(name: &'static str, on: bool) {
    if let Ok(mut g) = AB_OVERRIDE.lock() {
        *g = Some((name, on));
    }
}

pub fn ab_flag(name: &str) -> bool {
    #[cfg(not(feature = "no_std"))]
    if let Ok(g) = AB_OVERRIDE.lock() {
        if let Some((n, on)) = *g {
            if n == name {
                return on;
            }
        }
    }
    #[cfg(not(feature = "no_std"))]
    {
        let key = format!("RABUKA_AB_{}", name.to_ascii_uppercase());
        match std::env::var(&key) {
            Ok(v) => !matches!(v.trim(), "off" | "0" | "false" | "no"),
            Err(_) => true,
        }
    }
    #[cfg(feature = "no_std")]
    {
        let _ = name;
        true
    }
}

// ---------------------------------------------------------------------------
// The `recalculate_constants` skip-gate counters that lived here are GONE, and so is the
// gate. Five attempts were made and all are recorded at the top of that function; the
// fifth was sound over all five sources, free, passed the suite, and measured +0.2%.
//
// Two things are worth keeping from that, and both are the general lesson rather than
// this optimisation:
//
//   * the skip RATE is the number to trust for a conditional optimisation — it is
//     deterministic and per-mechanism, whereas gps is not comparable across builds
//     because a faster engine fits more games into the same warmup window. Build the
//     counter, measure the rate, then decide; do not decide from gps.
//   * `Timer::start` costs ~0.44 us, so a function at ~5 us cannot be resolved by
//     per-phase timers at all. Measure the rate, or measure end to end.
//
// Nothing here reported anything after the gate was removed, so the counters were dead.
// ---------------------------------------------------------------------------
