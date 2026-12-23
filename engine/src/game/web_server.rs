use crate::core::constants::CountCast;
use crate::{HashMap, HashSet};
use actix_cors::Cors;
use actix_files as fs;
use actix_web::{web, App, HttpResponse, HttpServer, Responder};
use actix_web_actors::ws;
use actix::{Actor, StreamHandler, Addr, SyncArbiter, ActorContext};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use rand::Rng;
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::card::CardDatabase;
#[cfg(feature = "server_debug")]
use crate::card::Card;
use crate::card_loader;
use crate::deck_builder;
use crate::deck_parser;
use crate::display;
use crate::game_setup::{ActionParameters, ActionType};
use crate::game_state::GameState;
use crate::player::Player;

pub use crate::display::{CardDisplay, GameStateDisplay, PlayerDisplay, StageDisplay, ZoneDisplay};

// ====================================================================
// Frame snapshot — lightweight board state using card IDs only
// (no full CardDisplay objects — the card database has all names/data)
// ====================================================================

#[derive(Debug,  Clone)]
#[cfg_attr(feature = "serde_support", derive( Serialize,  Deserialize))]
pub struct FrameSnapshot {
    pub frame: u64,
    pub turn: u8,
    pub phase: String,
    pub active_player: String,
    pub label: String,
    pub p1: FramePlayerState,
    pub p2: FramePlayerState,
    // The action that produced this frame (for delta sync)
    pub action: Option<FrameAction>,
}

#[derive(Debug,  Clone)]
#[cfg_attr(feature = "serde_support", derive( Serialize,  Deserialize))]
pub struct FrameAction {
    pub action_type: String,
    pub player_id: u8,
    pub card_id: Option<i16>,
    pub card_indices: Option<Vec<usize>>,
    pub stage_area: Option<String>,
    pub use_baton_touch: bool,
}

#[derive(Debug,  Clone)]
#[cfg_attr(feature = "serde_support", derive( Serialize,  Deserialize))]
pub struct FramePlayerState {
    pub hand: Vec<i16>,
    pub hand_count: usize,
    pub energy_count: usize,
    pub deck_count: usize,
    pub discard: Vec<i16>,
    pub stage: [i16; 3],
    pub stage_under: [Vec<i16>; 3],
    pub live_zone: Vec<i16>,
    pub success_live_zone: Vec<i16>,
}

impl FrameSnapshot {
    pub fn capture(game_state: &crate::game_state::GameState, frame: u64, label: String, action: FrameAction) -> Self {
        let p = |player: &crate::player::Player| FramePlayerState {
            hand: player.hand.cards.iter().copied().collect(),
            hand_count: player.hand.cards.len(),
            energy_count: player.energy_zone.active_count() as usize,
            deck_count: player.main_deck.cards.len(),
            discard: player.waitroom.cards.iter().copied().collect(),
            stage: player.stage.stage,
            stage_under: [
                player.stage.under_cards[0].iter().copied().collect(),
                player.stage.under_cards[1].iter().copied().collect(),
                player.stage.under_cards[2].iter().copied().collect(),
            ],
            live_zone: player.live_card_zone.cards.iter().copied().collect(),
            success_live_zone: player
                .success_live_card_zone
                .cards
                .iter()
                .copied()
                .collect(),
        };
        FrameSnapshot {
            frame,
            turn: game_state.turn_number,
            phase: format!("{:?}", game_state.current_phase),
            // PlayerId is an Arc<str> newtype (player.rs); FrameSnapshot wants
            // an owned String.
            active_player: game_state.active_player().id.to_string(),
            label,
            p1: p(&game_state.player1),
            p2: p(&game_state.player2),
            action: Some(action),
        }
    }
}

#[derive( Clone,  Debug)]
#[cfg_attr(feature = "serde_support", derive(Serialize,  Deserialize))]
pub struct ActionIndex {
    pub description: String,
    #[cfg_attr(
        feature = "serde_support",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub description_ja: Option<String>,
    pub action_type: String,
    pub parameters: Option<ActionParameters>,
    pub index: usize,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
struct GameStateResponse {
    #[cfg_attr(feature = "serde_support", serde(flatten))]
    game_state: display::GameStateDisplay,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    legal_actions: Option<Vec<ActionIndex>>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    ui_config: Option<UiConfig>,
    /// True when this is an AI room AND it is genuinely the AI seat's turn.
    ///
    /// The server plays the whole AI reply chain inline inside the human's
    /// `execute-action` (see `run_ai_replies`), so this is normally false by
    /// the time the browser sees it. It exists so the browser driver can be a
    /// genuine fallback instead of a competitor: `AiDriver.js` used to pick a
    /// RANDOM legal action and post it, which would race the real policy and
    /// silently corrupt any strategy test. Gating on this flag means a random
    /// move can only ever happen when the server did not drive, which is the
    /// one case where something has to move.
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    ai_turn: Option<bool>,
}

/// Minimal response for execute-action: only what the client needs to confirm
#[derive()]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
struct ActionResult {
    success: bool,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    error: Option<String>,
    frame_id: u64,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    state_delta: Option<GameStateDelta>,
}

/// Incremental state update = the action that was executed + any RNG results
#[derive()]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
struct GameStateDelta {
    frame_id: u64,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    phase: Option<crate::game_state::Phase>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    active_player: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    rps_winner: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    player1_rps_choice: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    player2_rps_choice: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    pending_choice: Option<serde_json::Value>,
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    legal_actions: Option<Vec<ActionIndex>>,
    // The action that was just executed - clients apply this locally
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    executed_action: Option<FrameAction>,
    // Any RNG results that must be synchronized (shuffles, coin flips)
    #[cfg_attr(feature = "serde_support", serde(skip_serializing_if = "Option::is_none"))]
    rng_results: Option<Vec<RngResult>>,
}

/// RNG result that must be synchronized across clients
#[derive()]
#[cfg_attr(feature = "serde_support", derive(Serialize))]
struct RngResult {
    rng_type: String,  // "shuffle", "coin_flip", "dice_roll"
    result: serde_json::Value,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]

pub struct ExecuteActionRequest {
    pub action_index: usize,

    pub stage_area: Option<String>, // Accept string from webapp, will parse to MemberArea

    pub action_type: Option<String>,

    pub card_id: Option<i16>, // Database card ID - reliable identifier

    pub card_index: Option<usize>, // Array position - kept for backward compatibility

    pub card_indices: Option<Vec<usize>>,

    pub card_no: Option<String>,

    pub use_baton_touch: Option<bool>,
}

#[derive( Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize,  Deserialize))]

pub struct RoomSession {
    pub session_id: String,

    pub player_id: i32,

    pub username: Option<String>,
}

#[derive( Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize,  Deserialize))]

pub struct Room {
    pub room_id: String,

    pub mode: String, // "sandbox" or "pvp"

    pub public: bool,

    /// True when the room's opponent is the browser-driven AI (VS AI).
    /// Lets execute-action return the full state in one round trip instead
    /// of the minimal ActionResult + follow-up GET used for 2-human PVP.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub is_ai_room: bool,

    /// Strategy version the AI seat plays in this room, as the raw registry
    /// name. Stored as a String rather than a `BotKind` so it round-trips
    /// through serde without needing `BotKind: Default`, and resolved by
    /// [`Room::ai_policy_kind`]. Per-room so a lobby can run several test
    /// matches at once, each against a different bot, without restarting the
    /// server. Unknown names degrade to the default rather than blocking play.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ai_policy: String,

    pub created_at: u64,

    pub last_active: u64,

    pub sessions: HashMap<String, RoomSession>, // session_id -> session

    pub usernames: HashMap<i32, String>, // player_id -> username

    pub custom_decks: Option<HashMap<i32, CustomDeck>>,

    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub game_state: Option<Arc<RwLock<GameState>>>, // Per-room game state

    // Per-room state (completely isolated from other rooms)
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub history: Vec<GameState>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub future: Vec<GameState>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub frame_counter: u64,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub frame_history: Vec<FrameSnapshot>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub cached_actions: Vec<ActionIndex>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub actions_dirty: bool,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub recording: bool,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub recording_data: Vec<u8>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub recording_before: Vec<u8>, // serialized state before pending action
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub recording_action: Option<(i16, u8)>, // pending action (card_id, type_idx)
}

impl Room {
    /// Resolve the room's stored policy name into a registry entry.
    ///
    /// Deliberately total: an unrecognized name falls back to v15 rather than
    /// erroring. This string arrives from a browser dropdown, and a stale tab
    /// or a typo should still produce a playable game — the alternative is a
    /// room that refuses to start, which is a far worse failure than playing
    /// the default opponent. v15 matches the web UI's selected default.
    pub fn ai_policy_kind(&self) -> crate::bot::registry::BotKind {
        let name = self.ai_policy.trim();
        if name.is_empty() {
            return crate::bot::registry::BotKind::V15;
        }
        if crate::bot::registry::BotKind::ALL.contains(&name) {
            crate::bot::registry::BotKind::parse(name)
        } else {
            log::warn!("unknown ai_policy {:?}, falling back to v15", self.ai_policy);
            crate::bot::registry::BotKind::V15
        }
    }
}

// WebSocket relay for WASM P2P
#[derive(Debug)]
pub struct RelayMessage {
    pub room_id: String,
    pub session_id: String,
    pub payload: String,
}

impl actix::Message for RelayMessage {
    type Result = ();
}

pub struct WsRelaySession {
    pub room_id: String,
    pub session_id: String,
    pub addr: Addr<WsRelayActor>,
}

impl Actor for WsRelaySession {
    type Context = ws::WebsocketContext<Self>;
}

impl StreamHandler<Result<ws::Message, ws::ProtocolError>> for WsRelaySession {
    fn handle(&mut self, msg: Result<ws::Message, ws::ProtocolError>, ctx: &mut Self::Context) {
        match msg {
            Ok(ws::Message::Text(text)) => {
                // Forward to relay actor for broadcasting
                self.addr.do_send(RelayMessage {
                    room_id: self.room_id.clone(),
                    session_id: self.session_id.clone(),
                    payload: text.to_string(),
                });
            }
            Ok(ws::Message::Close(reason)) => {
                ctx.close(reason);
                ctx.stop();
            }
            _ => {}
        }
    }
}

// Handle BroadcastText from relay actor
impl actix::Handler<BroadcastText> for WsRelaySession {
    type Result = ();

    fn handle(&mut self, msg: BroadcastText, ctx: &mut Self::Context) -> Self::Result {
        ctx.text(msg.text);
    }
}

// Message to broadcast text to a session
#[derive(Debug)]
pub struct BroadcastText {
    pub text: String,
}

impl actix::Message for BroadcastText {
    type Result = ();
}

pub struct WsRelayActor {
    // room_id -> session_id -> Addr<WsRelaySession>
    sessions: HashMap<String, HashMap<String, Addr<WsRelaySession>>>,
}

impl Actor for WsRelayActor {
    type Context = actix::SyncContext<Self>;
}

impl actix::Handler<RelayMessage> for WsRelayActor {
    type Result = ();

    fn handle(&mut self, msg: RelayMessage, _ctx: &mut Self::Context) -> Self::Result {
        if let Some(room_sessions) = self.sessions.get(&msg.room_id) {
            for (session_id, addr) in room_sessions {
                if session_id != &msg.session_id {
                    addr.do_send(BroadcastText { text: msg.payload.clone() });
                }
            }
        }
    }
}

// Message to register a new WebSocket session
#[derive(Debug)]
pub struct JoinRoomRelay {
    pub room_id: String,
    pub session_id: String,
    pub addr: Addr<WsRelaySession>,
}

impl actix::Message for JoinRoomRelay {
    type Result = ();
}

impl actix::Handler<JoinRoomRelay> for WsRelayActor {
    type Result = ();

    fn handle(&mut self, msg: JoinRoomRelay, _ctx: &mut Self::Context) -> Self::Result {
        self.sessions
            .entry(msg.room_id)
            .or_default()
            .insert(msg.session_id, msg.addr);
    }
}

// Message to unregister a WebSocket session
#[derive(Debug)]
pub struct LeaveRoomRelay {
    pub room_id: String,
    pub session_id: String,
}

impl actix::Message for LeaveRoomRelay {
    type Result = ();
}

impl actix::Handler<LeaveRoomRelay> for WsRelayActor {
    type Result = ();

    fn handle(&mut self, msg: LeaveRoomRelay, _ctx: &mut Self::Context) -> Self::Result {
        if let Some(room_sessions) = self.sessions.get_mut(&msg.room_id) {
            room_sessions.remove(&msg.session_id);
            if room_sessions.is_empty() {
                self.sessions.remove(&msg.room_id);
            }
        }
    }
}

#[derive( Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize,  Deserialize))]

pub struct CustomDeck {
    pub main: Vec<String>,

    pub energy: Vec<String>,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]

pub struct CreateRoomRequest {
    pub mode: Option<String>,

    pub public: Option<bool>,

    pub username: Option<String>,

    pub p0_deck: Option<Vec<String>>,

    pub p0_energy: Option<Vec<String>>,

    pub p1_deck: Option<Vec<String>>,

    pub p1_energy: Option<Vec<String>>,

    pub is_ai: Option<bool>,

    /// Which strategy version the AI seat plays. `None` means the default
    /// (v7). Parsed by `BotKind::parse`, so it accepts the same names as
    /// `bot_arena` / `bot_replay` (`v1`..`v8`, `random`, ...). An unknown
    /// name is NOT an error — it falls back to the default, because a typo in
    /// a UI dropdown should start a playable game, not a 400.
    pub ai_policy: Option<String>,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]

pub struct JoinRoomRequest {
    pub room_id: String,

    pub username: Option<String>,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]
pub struct SetUiConfigRequest {
    pub current_lang: Option<String>,
    pub perspective_player: Option<i32>,
    pub selected_turn: Option<i32>,
    pub selected_perf_turn: Option<i32>,
    pub show_friendly_abilities: Option<bool>,
    pub hotseat_mode: Option<bool>,
    pub replay_mode: Option<bool>,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]

pub struct InitGameRequest {
    pub deck: Option<String>,
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Deserialize))]

pub struct ExecCodeRequest {
    pub code: String,
}

#[derive( Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize,  Deserialize))]
pub struct UiConfig {
    pub current_lang: crate::game::language::Lang, // serialized as "jp" | "en"
    pub perspective_player: i32,       // 0 or 1
    pub selected_turn: i32,            // -1 means all
    pub selected_perf_turn: i32,       // -1 means latest
    pub show_friendly_abilities: bool, // Display friendly ability names
    pub hotseat_mode: bool,
    pub replay_mode: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            current_lang: crate::game::language::Lang::default(),
            perspective_player: 0,
            selected_turn: -1,
            selected_perf_turn: -1,
            show_friendly_abilities: false,
            hotseat_mode: false,
            replay_mode: false,
        }
    }
}

/// One graded move in the server-wide review log, tagged with the room it
/// came from: `undo` in room A used to pop whatever was newest, possibly
/// room B's entry (and redo never restores it).
pub struct ReviewLogEntry {
    pub room_id: Option<String>,
    pub entry: crate::bot::solver::analyze::MoveReviewEntry,
}

pub struct AppState {
    pub game_state: Arc<RwLock<GameState>>,

    pub rooms: Arc<Mutex<HashMap<String, Room>>>,

    pub ui_config: Arc<Mutex<UiConfig>>,

    pub card_database: Arc<CardDatabase>,

    pub deck_lists: Arc<Vec<deck_parser::DeckList>>,

    pub card_registry: Arc<serde_json::Value>,

    pub history: Arc<Mutex<Vec<GameState>>>,

    pub future: Arc<Mutex<Vec<GameState>>>,

    pub custom_decks: Arc<Mutex<HashMap<i32, Vec<String>>>>,

    pub custom_energy_decks: Arc<Mutex<HashMap<i32, Vec<String>>>>,

    pub frame_counter: Arc<Mutex<u64>>,

    pub frame_history: Arc<Mutex<Vec<FrameSnapshot>>>,

    pub review_log: Arc<Mutex<Vec<ReviewLogEntry>>>,

    pub cached_actions: Arc<Mutex<Vec<ActionIndex>>>,

    pub actions_dirty: Arc<Mutex<bool>>,

    pub room_broadcasts: Arc<Mutex<HashMap<String, tokio::sync::broadcast::Sender<u64>>>>,

    // WebSocket relay actor for WASM P2P
    pub relay_addr: actix::Addr<WsRelayActor>,
}

fn get_room_id_from_req(req: &actix_web::HttpRequest) -> Option<String> {
    req.headers()
        .get("X-Room-Id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_uppercase())
}

fn get_session_token_from_req(req: &actix_web::HttpRequest) -> Option<String> {
    req.headers()
        .get("X-Session-Token")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn resolve_game_state_arc(data: &AppState, req: &actix_web::HttpRequest) -> Arc<RwLock<GameState>> {
    if let Some(room_id) = get_room_id_from_req(req) {
        let rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get(&room_id) {
            if let Some(ref gs) = room.game_state {
                return gs.clone();
            }
        }
    }
    // No X-Room-Id header or room not found: return global state.
    // Per-room requests must supply X-Room-Id to get a room-specific state.
    data.game_state.clone()
}

macro_rules! lock_state {
    ($arc:expr, $mode:ident) => {{
        match ($arc).$mode() {
            Ok(guard) => guard,
            Err(e) => {
                log::debug!("Lock poisoned: {}", e);
                return HttpResponse::InternalServerError().json("Internal error");
            }
        }
    }};
}

/// Lock a `Mutex`, recovering from poisoning instead of panicking.
/// A panic mid-critical-section poisons the lock but rarely leaves the data
/// unusable; `.unwrap()` here turned one panic into a cascade across every
/// later request handler.
fn lock_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock_recover()
}

trait LockRecoverExt<T> {
    fn lock_recover(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> LockRecoverExt<T> for std::sync::Mutex<T> {
    fn lock_recover(&self) -> std::sync::MutexGuard<'_, T> {
        match self.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                log::warn!("mutex poisoned; recovering inner guard");
                poisoned.into_inner()
            }
        }
    }
}

fn invalidate_actions(data: &AppState, room_id: Option<&str>) {
    if let Some(rid) = room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.actions_dirty = true;
            }
        }
    } else if let Ok(mut dirty) = data.actions_dirty.lock() {
        *dirty = true;
    }
}

fn read_actions(data: &AppState, room_id: Option<&str>) -> Vec<ActionIndex> {
    if let Some(rid) = room_id {
        if let Ok(rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get(rid) {
                return room.cached_actions.clone();
            }
        }
    }
    // Fallback to global cached actions
    if let Ok(cache) = data.cached_actions.lock() {
        return cache.clone();
    }
    Vec::new()
}

fn build_action_indexes(game_state: &GameState) -> Vec<ActionIndex> {
    crate::game_setup::generate_possible_actions(game_state)
        .into_iter()
        .enumerate()
        .map(|(i, a)| ActionIndex {
            description: a.description,
            description_ja: a.description_ja,
            action_type: a.action_type.to_string(),
            parameters: a.parameters,
            index: i,
        })
        .collect::<Vec<_>>()
}

fn ensure_actions(data: &AppState, game_state: &GameState, room_id: Option<&str>) {
    if let Some(rid) = room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                if room.actions_dirty {
                    room.actions_dirty = false;
                    room.cached_actions = build_action_indexes(game_state);
                }
                return;
            }
        }
    }
    // Fallback to global cached actions
    if let Ok(mut dirty) = data.actions_dirty.lock() {
        if *dirty {
            *dirty = false;
            if let Ok(mut cache) = data.cached_actions.lock() {
                *cache = build_action_indexes(game_state);
            }
        }
    }
}

/// Push the undo snapshot (skipping if this was a choice-boundary resume) and
/// handle any ability-engine snapshot_requested flag. Shared by room + global.
fn push_undo_snapshot(
    history: &mut Vec<GameState>,
    snapshot: &GameState,
    game_state: &mut GameState,
    had_choice_before: bool,
) {
    // Fresh action: push before-state as undo point.
    // Resume: the before-state is already in history (was pushed as the
    // choice-boundary snapshot from the previous call), so skip it.
    if !had_choice_before {
        history.push(snapshot.clone());
    }
    // If the ability engine created a new pending choice at a choice
    // boundary, push the current state so undo can step back to just before it.
    if game_state.ability_queue.snapshot_requested {
        game_state.ability_queue.snapshot_requested = false;
        history.push(game_state.clone());
    }
}

/// Build a short human-readable label for a frame snapshot.
fn frame_label(action_type: Option<&str>, card_no: Option<&str>) -> String {
    format!(
        "{}{}",
        action_type.unwrap_or("?"),
        card_no.map(|n| format!(": {}", n)).unwrap_or_default(),
    )
}

/// Recording hook shared by the request path and the AI reply loop:
/// buffer (state, action) for each step, flushing to file at game end.
/// Extracted verbatim so server-driven AI moves record exactly like
/// human-driven ones instead of silently dropping training pairs.
fn record_room_move(
    room: &mut Room,
    rid: &str,
    snapshot: &GameState,
    game_state: &GameState,
    action_type: Option<&str>,
    card_id: Option<i16>,
) {
    // Recording hook: buffer (state, action) for each step
    if room.recording && room.recording_before.is_empty() {
        // First action: just buffer the before-state
        room.recording_before = serialize_p1_state(snapshot);
        room.recording_action = Some((
            card_id.unwrap_or(0),
            action_type_to_idx(action_type),
        ));
    } else if room.recording {
        // Subsequent action: write previous buffered pair + current before-state
        let state_bytes = serialize_p1_state(snapshot);
        let (cid, aidx) = room.recording_action.unwrap_or((0, 0));
        room.recording_data
            .extend_from_slice(&room.recording_before);
        room.recording_data.extend_from_slice(&cid.to_le_bytes());
        room.recording_data.push(aidx);
        room.recording_data.extend_from_slice(&0f32.to_le_bytes()); // reward placeholder
        room.recording_data.extend_from_slice(&state_bytes);
        // Buffer current state+action for next write
        room.recording_before = state_bytes;
        room.recording_action = Some((
            card_id.unwrap_or(0),
            action_type_to_idx(action_type),
        ));
    }
    // Check game end — if over, flush recording to file
    if game_state.game_result != crate::game_state::GameResult::Ongoing
        && room.recording
    {
        let outcome = match game_state.game_result {
            crate::game_state::GameResult::FirstAttackerWins => 1.0f32,
            crate::game_state::GameResult::SecondAttackerWins => -1.0f32,
            _ => 0.0f32,
        };
        // Update reward for last buffered pair
        if let Some((cid, aidx)) = room.recording_action.take() {
            room.recording_data
                .extend_from_slice(&room.recording_before);
            room.recording_data.extend_from_slice(&cid.to_le_bytes());
            room.recording_data.push(aidx);
            room.recording_data
                .extend_from_slice(&outcome.to_le_bytes());
            // Last action: no next state, repeat current
            room.recording_data
                .extend_from_slice(&room.recording_before);
        }
        // Write to file
        let log_path = format!("../recording_{}.bin", rid);
        if let Ok(mut f) = std::fs::File::create(&log_path) {
            use std::io::Write;
            let _ = f.write_all(&room.recording_data);
            log::info!("Recording saved to {}", log_path);
        }
        room.recording = false;
        room.recording_data.clear();
        room.recording_before.clear();
    }
}

/// Upper bound on server-driven AI replies per execute-action request.
/// A normal turn needs a handful of moves; the cap only guards against a
/// pathological action loop wedging the HTTP worker. The browser-driven
/// AiDriver remains as a fallback and continues from the version poll if
/// the cap is ever hit with the AI still to act.
const AI_REPLY_MOVE_CAP: usize = 60;

/// Build the frame-history entry for one server-driven AI move from the
/// picked action's parameters.
fn ai_frame_action(action: &crate::game_setup::Action, ai_pid: u8) -> FrameAction {
    let p = action.parameters.as_ref();
    FrameAction {
        action_type: action.action_type.to_string(),
        player_id: ai_pid,
        card_id: p.and_then(|x| x.card_id),
        card_indices: p.and_then(|x| x.card_indices.as_ref().map(|v| v.to_vec())),
        stage_area: p.and_then(|x| x.stage_area.clone()),
        use_baton_touch: p.and_then(|x| x.use_baton_touch).unwrap_or(false),
    }
}

/// Commit one AI reply move with the same per-room bookkeeping a sequential
/// execute-action request would have produced (undo snapshot, frame history,
/// recording, activity stamp), so rewind, replay and recording stay coherent.
fn commit_room_move(
    data: &AppState,
    room_id: Option<&str>,
    game_state: &mut GameState,
    snapshot: &GameState,
    had_choice_before: bool,
    frame_action: FrameAction,
    label: String,
) {
    if let Some(rid) = room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                push_undo_snapshot(
                    &mut room.history,
                    snapshot,
                    game_state,
                    had_choice_before,
                );
                room.future.clear();
                room.actions_dirty = true;
                room.frame_counter += 1;
                record_room_move(
                    room,
                    rid,
                    snapshot,
                    game_state,
                    Some(frame_action.action_type.as_str()),
                    frame_action.card_id,
                );
                room.frame_history.push(FrameSnapshot::capture(
                    game_state,
                    room.frame_counter,
                    label,
                    frame_action,
                ));
                room.last_active = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
            }
        }
    }
}

/// Play the AI opponent's replies inline in an AI room until the human
/// (`human_pid`) can act again or the game ends. Turn routing reuses the
/// engine contract (`can_player_act`) and the console driver's policy
/// (`ai_pick_action` / `ai_handle_choice`), so RPS, turn order, mulligan,
/// live-set and ability choices all route exactly like the embedded match
/// loop. Returns the number of AI moves committed.
fn run_ai_replies(
    data: &AppState,
    room_id: Option<&str>,
    game_state: &mut GameState,
    human_pid: i32,
    policy: crate::bot::registry::BotKind,
) -> usize {
    use crate::game_setup::ActionType;
    let ai_pid: u8 = if human_pid == 0 { 1 } else { 0 };
    let mut moves = 0usize;
    crate::turn::TurnEngine::check_victory_condition(game_state);
    while moves < AI_REPLY_MOVE_CAP {
        if game_state.game_result != crate::game_state::GameResult::Ongoing {
            break;
        }
        if game_state.can_player_act(human_pid) {
            break;
        }
        let _ = settle_single_player_state(game_state);
        if game_state.game_result != crate::game_state::GameResult::Ongoing {
            break;
        }
        if game_state.can_player_act(human_pid) {
            break;
        }
        if game_state.is_loop_detected() {
            break;
        }
        let had_choice_before = game_state.has_pending_choice();
        let acts = crate::game_setup::generate_possible_actions(game_state);
        if acts.is_empty() {
            break;
        }
        let Some(action) =
            crate::game::match_runner::ai_pick_action_bot(game_state, &acts, ai_pid, policy)
        else {
            break;
        };
        if matches!(
            action.action_type,
            ActionType::RockChoice | ActionType::PaperChoice | ActionType::ScissorsChoice
        ) {
            game_state.pending_rps_player_id = Some(ai_pid);
        }
        let snapshot = game_state.clone();
        let frame_action = ai_frame_action(&action, ai_pid);
        let params = action.parameters.clone();
        let result = crate::turn::TurnEngine::execute_main_phase_action(
            game_state,
            &action.action_type,
            params.as_ref().and_then(|p| p.card_id),
            params.as_ref().and_then(|p| p.card_indices.clone()),
            params.as_ref().and_then(|p| {
                p.stage_area
                    .as_ref()
                    .and_then(|s| s.parse::<crate::zones::MemberArea>().ok())
            }),
            params.as_ref().and_then(|p| p.use_baton_touch),
        );
        if result.is_err() {
            break;
        }
        let _ = settle_single_player_state(game_state);
        game_state.reset_loop_detection();
        let label = format!("AI: {}", frame_action.action_type);
        commit_room_move(
            data,
            room_id,
            game_state,
            &snapshot,
            had_choice_before,
            frame_action,
            label,
        );
        moves += 1;
    }
    moves
}

/// Lightweight version endpoint for polling — returns a sequence number
/// that increments on each state change. Clients should only fetch the full
/// /api/game-state when this version differs from their last known value.
async fn get_game_state_version(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
) -> impl Responder {
    let room_id = get_room_id_from_req(&req);
    let version = if let Some(ref rid) = room_id {
        let rooms = lock_recover(&data.rooms);
        rooms.get(rid).map(|r| r.frame_counter).unwrap_or(0)
    } else {
        *lock_recover(&data.frame_counter)
    };
    HttpResponse::Ok().json(serde_json::json!({ "version": version }))
}

pub async fn get_game_state(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
) -> impl Responder {
    let room_id_str = get_room_id_from_req(&req);
    let session_token = get_session_token_from_req(&req);

    // If room exists but game_state is not yet initialized, return a waiting response
    if let Some(ref rid) = room_id_str {
        let rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get(rid) {
            if room.game_state.is_none() {
                let players_ready = room.custom_decks.as_ref().map(|d| d.len()).unwrap_or(0);
                return HttpResponse::Ok().json(serde_json::json!({
                    "room_not_ready": true,
                    "room_id": rid,
                    "mode": room.mode,
                    "players_ready": players_ready,
                }));
            }
        } else {
            // Room was destroyed (opponent left or game ended)
            return HttpResponse::Ok().json(serde_json::json!({
                "room_closed": true,
                "room_id": rid,
            }));
        }
    }

    let gs_arc = resolve_game_state_arc(&data, &req);
    let game_state = lock_state!(gs_arc, read);
    ensure_actions(&data, &game_state, room_id_str.as_deref());
    let mut display = crate::display::game_state_to_display(&game_state);
    let actions = read_actions(&data, room_id_str.as_deref());
    drop(game_state);

    let mut requester_player_id = None;
    if let Some(ref rid) = room_id_str {
        // Copy what the room says and DROP the rooms guard before taking the
        // game-state lock: the write paths hold game state and then lock
        // rooms (C235), so holding rooms while waiting for gs can deadlock.
        let (mode, session_pid) = {
            let rooms = lock_recover(&data.rooms);
            match rooms.get(rid) {
                Some(room) => (
                    room.mode.clone(),
                    session_token
                        .as_ref()
                        .and_then(|token| room.sessions.get(token))
                        .map(|sess| sess.player_id),
                ),
                None => (String::new(), None),
            }
        };
        if !mode.is_empty() {
            display.mode = mode.clone();
            if mode == "pvp" || mode == "pve" {
                requester_player_id = session_pid;

                if let Some(pid) = requester_player_id {
                    let gs = lock_state!(gs_arc, read);
                    filter_display_for_player(&mut display, &gs, pid);
                    drop(gs);
                } else {
                    // PVP room but no session — treat as spectator, block all actions
                    display.waiting_for_opponent = true;
                }
            }
        }
    }
    if let Some(pid) = requester_player_id {
        let gs = lock_state!(gs_arc, read);
        if !pvp_player_can_act(&gs, pid) {
            display.waiting_for_opponent = true;
        }
        drop(gs);
    }

    let ui_config = lock_recover(&data.ui_config).clone();
    let final_actions = if display.waiting_for_opponent {
        display.pending_choice = None;
        None
    } else {
        Some(actions)
    };
    // Server-authoritative "is it the AI's move": the browser driver may act
    // only when this is true. The AI seat is the one the requester is not.
    let ai_turn = room_id_str.as_deref().and_then(|rid| {
        data.rooms
            .lock()
            .ok()
            .and_then(|r| r.get(rid).map(|room| room.is_ai_room))
    });
    let ai_turn = match (ai_turn, requester_player_id) {
        (Some(true), Some(human)) => {
            let gs = lock_state!(gs_arc, read);
            Some(!gs.can_player_act(human) && gs.can_player_act(1 - human))
        }
        (Some(true), None) => Some(false),
        _ => Some(false),
    };
    HttpResponse::Ok().json(GameStateResponse {
        game_state: display,
        legal_actions: final_actions,
        ui_config: Some(ui_config),
        ai_turn,
    })
}

async fn get_actions(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let room_id_str = get_room_id_from_req(&req);
    let gs_arc = resolve_game_state_arc(&data, &req);
    let game_state = lock_state!(gs_arc, read);
    ensure_actions(&data, &game_state, room_id_str.as_deref());
    let actions = read_actions(&data, room_id_str.as_deref());
    drop(game_state);
    HttpResponse::Ok().json(serde_json::json!({ "actions": actions }))
}

/// Lightweight legal actions endpoint - returns only action types for quick polling
async fn get_legal_actions(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let gs_arc = resolve_game_state_arc(&data, &req);
    let game_state = lock_state!(gs_arc, read);
    let actions = crate::game_setup::generate_possible_actions(&game_state)
        .into_iter()
        .map(|a| {
            let mut obj = serde_json::json!({
                "action_type": a.action_type.to_string(),
                "description": a.description
            });
            if let Some(ja) = a.description_ja {
                obj["description_ja"] = serde_json::Value::String(ja);
            }
            obj
        })
        .collect::<Vec<_>>();
    drop(game_state);
    HttpResponse::Ok().json(serde_json::json!({ "actions": actions }))
}

fn actions_with_index(game_state: &GameState) -> Vec<ActionIndex> {
    crate::game_setup::generate_possible_actions(game_state)
        .into_iter()
        .enumerate()
        .map(|(i, a)| ActionIndex {
            description: a.description,
            description_ja: a.description_ja,
            action_type: a.action_type.to_string(),
            parameters: a.parameters,
            index: i,
        })
        .collect()
}

fn settle_single_player_state(game_state: &mut GameState) -> Result<(), String> {
    crate::game_setup::settle_single_player_state(game_state);
    Ok(())
}

/// For PVP: determine if `player_id` (0 or 1) is allowed to act in the current game state.
/// Returns `true` if the player can submit actions, `false` if they should wait.
pub fn pvp_player_can_act(game_state: &GameState, player_id: i32) -> bool {
    game_state.can_player_act(player_id)
}

/// Filter the game state display to hide information from the opponent
/// based on the requesting player's perspective. Only applied in PVP mode.
fn filter_display_for_player(
    display: &mut GameStateDisplay,
    game_state: &GameState,
    requester_player_id: i32,
) {
    let hide_card = |card: &mut CardDisplay| {
        card.card_no = "-1".to_string();
        card.name = "Hidden Card".to_string();
        card.card_type = "Hidden".to_string();
        card.ability_text = None;
        card.base_heart = None;
        card.id = -1;
        card.hidden = true;
        card.orientation = None;
        card.cost = None;
        card.blade = 0;
        card.total_blade = 0;
        card.bonus_blade = 0;
        card.bonus_hearts.clear();
        card.bonus_score = 0;
        card.bonus_cost = 0;
        card.heart_transform = None;
        // Set/override badges and gained-ability triggers are per-card figures
        // too: a face-down card carrying `set_blade`/`set_hearts`/`set_score`/
        // `set_cost` or a trigger badge leaks the modifiers it received.
        card.set_blade = 0;
        card.set_hearts.clear();
        card.set_score = 0;
        card.set_cost = 0;
        card.bonus_triggers.clear();
    };

    // Collect the ids of cards about to be hidden so bonus attribution
    // (effect_attribution / ability_applications) can be stripped for them —
    // a face-down card must not leak its sources or received bonuses.
    let mut hidden_target_ids: Vec<i16> = Vec::new();

    // Determine opponent player index (0 for player1, 1 for player2)
    let opp_idx = if requester_player_id == 0 { 1 } else { 0 };

    // 1. Always hide opponent's hand cards
    let opp_hand = if opp_idx == 1 {
        &mut display.player2.hand
    } else {
        &mut display.player1.hand
    };
    for card in &mut opp_hand.cards {
        hidden_target_ids.push(card.id);
        hide_card(card);
    }

    // 2. Hide opponent's live zone cards if they haven't performed yet
    //    Opponent has performed when:
    //    - Phase is LiveVictoryDetermination or SecondAttackerPerformance (both performed)
    //    - Phase is FirstAttackerPerformance AND opponent is the first attacker
    let opponent_is_first_attacker = if opp_idx == 0 {
        game_state.player1.is_first_attacker
    } else {
        !game_state.player1.is_first_attacker
    };

    let opponent_performed = match game_state.current_phase {
        crate::game_state::Phase::LiveVictoryDetermination
        | crate::game_state::Phase::SecondAttackerPerformance => true,
        crate::game_state::Phase::FirstAttackerPerformance => opponent_is_first_attacker,
        _ => false,
    };

    if !opponent_performed {
        let opp_live = if opp_idx == 1 {
            &mut display.player2.live_zone
        } else {
            &mut display.player1.live_zone
        };
        for card in &mut opp_live.cards {
            hidden_target_ids.push(card.id);
            hide_card(card);
        }
    }

    // 3. Hide opponent's RPS choice until resolution is complete
    //    (prevents P2 from seeing P1's choice before submitting their own).
    if game_state.rps_winner.is_none() {
        if requester_player_id == 0 {
            display.player2_rps_choice = None;
        } else {
            display.player1_rps_choice = None;
        }
    }

    // 4. If the pending choice is routed to a player different from the requester,
    //    remove the entire pending_choice so the opponent's card data doesn't leak.
    //    Also remove if choice_player_id is missing (defensive: never leak opponent choices).
    if let Some(ref pending) = display.pending_choice {
        let cpid = pending.get("choice_player_id").and_then(|v| v.as_str());
        let requester_str = if requester_player_id == 0 { "p1" } else { "p2" };
        match cpid {
            Some(cpid) if cpid == requester_str => {}
            _ => {
                display.pending_choice = None;
            }
        }
    }

    // 5. Strip bonus attribution and application traces that target hidden
    // cards so face-down information never leaks through the UI overlays.
    if !hidden_target_ids.is_empty() {
        display
            .effect_attribution
            .retain(|target, _| !hidden_target_ids.contains(target));
        display
            .ability_applications
            .retain(|app| !hidden_target_ids.contains(&app.target_card_id));
    }
}

pub async fn execute_action(
    data: web::Data<AppState>,
    req: web::Json<ExecuteActionRequest>,
    http_req: actix_web::HttpRequest,
) -> impl Responder {
    let action_type = match req.action_type.as_ref() {
        None => ActionType::Pass,
        Some(t) => match t.parse::<ActionType>() {
            Ok(parsed) => parsed,
            Err(_) => {
                return HttpResponse::BadRequest()
                    .json(serde_json::json!({ "error": format!("Unknown action_type: {}", t) }));
            }
        },
    };

    // PVP: verify the requesting player is allowed to act
    // IMPORTANT: do NOT call resolve_game_state_arc while holding the rooms lock
    // (std::sync::Mutex is not reentrant — same thread would deadlock)
    let exec_room_id_str = get_room_id_from_req(&http_req);
    let pvp_player_pid = exec_room_id_str.as_deref().and_then(|rid| {
        let rooms = lock_recover(&data.rooms);
        rooms.get(rid).and_then(|room| {
            if room.mode != "pvp" && room.mode != "pve" {
                return None;
            }
            let token = get_session_token_from_req(&http_req)?;
            room.sessions.get(&token).map(|s| s.player_id)
        })
    });
    let gs_arc = resolve_game_state_arc(&data, &http_req);
    if let Some(pid) = pvp_player_pid {
        let gs = lock_state!(gs_arc, read);
        if action_type != ActionType::Concede && !pvp_player_can_act(&gs, pid) {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "error": "It's not your turn. Waiting for opponent."
            }));
        }
        drop(gs);
    }

    // Check if there was already a pending choice before this action
    // (i.e. this is a resume, not a fresh action).
    // Hold the read lock for both checks atomically to avoid TOCTOU races.
    let (had_choice_before, snapshot) = {
        let gs = lock_state!(gs_arc, read);
        (gs.has_pending_choice(), gs.clone())
    };
    let mut game_state = lock_state!(gs_arc, write);

    // PVP RPS: set transient player_id so the handler routes to the correct player
    if matches!(
        action_type,
        ActionType::RockChoice | ActionType::PaperChoice | ActionType::ScissorsChoice
    ) {
        game_state.pending_rps_player_id = pvp_player_pid.map(|p| p as u8);
    }

    let result = if action_type == ActionType::Concede {
        game_state.concede(pvp_player_pid.unwrap_or(0) as u8)
    } else {
        crate::turn::TurnEngine::execute_main_phase_action(
            &mut game_state,
            &action_type,
            req.card_id,
            req.card_indices
                .as_ref()
                .map(|v| smallvec::SmallVec::from_slice(v)),
            req.stage_area
                .as_ref()
                .and_then(|s| s.parse::<crate::zones::MemberArea>().ok()),
            req.use_baton_touch,
        )
    };

    match result {
        Ok(_) => {
            if let Err(e) = settle_single_player_state(&mut game_state) {
                return HttpResponse::BadRequest().json(serde_json::json!({ "error": e }));
            }

            // Use per-room state when available (same commit helper as AI replies).
            if let Some(ref rid) = exec_room_id_str {
                let label = frame_label(req.action_type.as_deref(), req.card_no.as_deref());
                let frame_action = FrameAction {
                    action_type: req.action_type.as_deref().unwrap_or("Unknown").to_string(),
                    player_id: pvp_player_pid.map(|p| p as u8).unwrap_or(0),
                    card_id: req.card_id,
                    card_indices: req.card_indices.clone(),
                    stage_area: req.stage_area.clone(),
                    use_baton_touch: req.use_baton_touch.unwrap_or(false),
                };
                commit_room_move(
                    &data,
                    Some(rid),
                    &mut game_state,
                    &snapshot,
                    had_choice_before,
                    frame_action,
                    label,
                );
            } else {
                let mut history = lock_recover(&data.history);
                push_undo_snapshot(&mut history, &snapshot, &mut game_state, had_choice_before);
                drop(history);
                lock_recover(&data.future).clear();
                invalidate_actions(&data, None);
                let mut fc = lock_recover(&data.frame_counter);
                *fc += 1;
                let label = frame_label(req.action_type.as_deref(), req.card_no.as_deref());
                let frame_action = FrameAction {
                    action_type: req.action_type.as_deref().unwrap_or("Unknown").to_string(),
                    player_id: pvp_player_pid.map(|p| p as u8).unwrap_or(0),
                    card_id: req.card_id,
                    card_indices: req.card_indices.clone(),
                    stage_area: req.stage_area.clone(),
                    use_baton_touch: req.use_baton_touch.unwrap_or(false),
                };
                data.frame_history
                    .lock_recover()
                    .push(FrameSnapshot::capture(&game_state, *fc, label, frame_action));
            }

            // Room flags for the reply loop and the response shape below.
            let (is_pvp, room_is_ai, room_ai_policy) = exec_room_id_str
                .as_ref()
                .map(|rid| {
                    data.rooms.lock().ok().and_then(|r| {
                        r.get(rid).map(|room| {
                            (
                                room.mode.as_str() == "pvp",
                                room.is_ai_room,
                                room.ai_policy_kind(),
                            )
                        })
                    })
                    .unwrap_or((false, false, crate::bot::registry::BotKind::V15))
                })
                .unwrap_or((false, false, crate::bot::registry::BotKind::V15));

            // VS AI rooms: play the AI's replies inline so one request
            // covers the full exchange — no per-move round trips, no
            // "AI thinking" stall. The write lock is held throughout, so
            // a concurrent browser-driven AI request simply blocks and is
            // then rejected as not-its-turn (or idles with nothing to do).
            if room_is_ai {
                if let Some(human_pid) = pvp_player_pid {
                    let ai_moves = run_ai_replies(
                        &data,
                        exec_room_id_str.as_deref(),
                        &mut game_state,
                        human_pid,
                        room_ai_policy,
                    );
                    log::debug!("[AI_REPLY] committed {} {} moves", ai_moves, room_ai_policy.name());
                }
            }

            // Capture frame_id before releasing write lock
            let frame_id = if let Some(ref rid) = exec_room_id_str {
                data.rooms.lock().ok().and_then(|r| r.get(rid).map(|room| room.frame_counter)).unwrap_or(0)
            } else {
                *lock_recover(&data.frame_counter)
            };

            // Release write lock before building display
            drop(game_state);

            // Quackle-style move review: grade non-PvP human moves against v15
            // (after releasing the write lock so gameplay stays non-blocking).
            if !is_pvp || room_is_ai {
                let next_move_no = lock_recover(&data.review_log).len() + 1;
                if let Some(entry) = crate::bot::solver::analyze::grade_move(
                    &snapshot,
                    &action_type,
                    req.card_id,
                    req.stage_area.as_deref(),
                    req.use_baton_touch,
                    next_move_no,
                ) {
                    let mut log = lock_recover(&data.review_log);
                    log.push(ReviewLogEntry {
                        room_id: exec_room_id_str.clone(),
                        entry,
                    });
                }
            }

            // Notify SSE clients that state changed. All room modes notify
            // (undo/redo/exec_code/set_deck already do); the pvp-only gate
            // here just starved sandbox rooms of pushes for no benefit —
            // rooms with no listeners are a no-op send.
            if let Some(rid) = get_room_id_from_req(&http_req) {
                notify_room_clients(&data, &rid);
            }

            // For 2-human PVP, return minimal ActionResult; for sandbox/PVE
            // — and for VS AI rooms (AI replies already committed above) —
            // return the full state so the actor needs no follow-up GET.
            // (is_pvp / room_is_ai were resolved before the reply loop.)
            if is_pvp && !room_is_ai {
                HttpResponse::Ok().json(ActionResult {
                    success: true,
                    error: None,
                    frame_id,
                    state_delta: None,
                })
            } else {
                let game_state = lock_state!(gs_arc, read);
                let mut display = crate::display::game_state_to_display(&game_state);
                if let Some(ref rid) = exec_room_id_str {
                    if let Ok(rooms) = data.rooms.lock() {
                        if let Some(room) = rooms.get(rid) {
                            display.mode = room.mode.clone();
                        }
                    }
                }
                if let Some(pid) = pvp_player_pid {
                    filter_display_for_player(&mut display, &game_state, pid);
                    if !pvp_player_can_act(&game_state, pid) {
                        display.waiting_for_opponent = true;
                    }
                }
                ensure_actions(&data, &game_state, exec_room_id_str.as_deref());
                let actions = read_actions(&data, exec_room_id_str.as_deref());
                let final_actions = if display.waiting_for_opponent {
                    None
                } else {
                    Some(actions)
                };
                // `run_ai_replies` above already played the AI's whole reply
                // chain, so by here it is normally the human's turn again.
                // Carry the same server-side `ai_turn` flag the GET returns so
                // the browser driver cannot inject a random move into a game
                // the server just finished driving.
                //
                // The human-must-not-be-able-to-act half matters: RPS offers
                // both seats a choice, so "the AI can act" alone would report
                // the AI on move at deal time and park a fresh game.
                let ai_turn = match (room_is_ai, pvp_player_pid) {
                    (true, Some(human)) => {
                        !game_state.can_player_act(human)
                            && game_state.can_player_act(1 - human)
                    }
                    _ => false,
                };
                HttpResponse::Ok().json(GameStateResponse {
                    game_state: display,
                    legal_actions: final_actions,
                    ui_config: None,
                    ai_turn: Some(ai_turn),
                })
            }
        }
        Err(e) => HttpResponse::BadRequest().json(serde_json::json!({ "error": e })),
    }
}

/// Delta endpoint: returns only fields that changed since `since` frame
async fn game_state_delta(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> impl Responder {
    let room_id_str = get_room_id_from_req(&req);
    let since = query.get("since").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    
    let gs_arc = resolve_game_state_arc(&data, &req);
    let game_state = lock_state!(gs_arc, read);
    
    // For now, return current state with frame_id if it's newer than `since`
    let current_frame = if let Some(ref rid) = room_id_str {
        data.rooms.lock().ok().and_then(|r| r.get(rid).map(|room| room.frame_counter)).unwrap_or(0)
    } else {
        *lock_recover(&data.frame_counter)
    };
    
    if since >= current_frame {
        return HttpResponse::Ok().json(serde_json::json!({
            "frame_id": current_frame,
            "no_changes": true
        }));
    }
    
    // Build minimal delta - for now return key fields that commonly change
    let mut display = crate::display::game_state_to_display(&game_state);
    if let Some(ref rid) = room_id_str {
        if let Ok(rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get(rid) {
                display.mode = room.mode.clone();
            }
        }
    }
    
    let session_token = get_session_token_from_req(&req);
    let pvp_player_pid = room_id_str.as_deref().and_then(|rid| {
        data.rooms.lock().ok().and_then(|rooms| {
            rooms.get(rid).and_then(|room| {
                if room.mode != "pvp" && room.mode != "pve" { return None; }
                session_token.as_ref().and_then(|token| room.sessions.get(token)).map(|s| s.player_id)
            })
        })
    });
    
if let Some(pid) = pvp_player_pid {
        filter_display_for_player(&mut display, &game_state, pid);
    }

    // Find the frame at `since` for comparison. Rooms keep their OWN frame
    // history (`Room::frame_history`, written by commit_room_move) - the
    // global one is only for the single-player default, so in a room the
    // lookup never matched and `executed_action`/`phase` were always absent.
    let old_frame = if since > 0 && since < current_frame {
        match room_id_str.as_deref() {
            Some(rid) => {
                let rooms = lock_recover(&data.rooms);
                rooms
                    .get(rid)
                    .and_then(|room| room.frame_history.iter().find(|f| f.frame == since).cloned())
            }
            None => {
                let frames = lock_recover(&data.frame_history);
                frames.iter().find(|f| f.frame == since).cloned()
            }
        }
    } else {
        None
    };

    let phase_changed = old_frame.as_ref().map(|f| f.phase != format!("{:?}", game_state.current_phase)).unwrap_or(false);
    
    // Get the executed action from the latest frame
    let executed_action = old_frame.and_then(|f| f.action);
    
    // Hide the opponent's RPS choice until resolution is complete - the same
    // rule `filter_display_for_player` applies to the full state. The delta
    // used to ship both choices raw, so a PVP client polling `?since=N` saw
    // the opponent's pick before submitting its own.
    let (player1_rps_choice, player2_rps_choice) = match pvp_player_pid {
        Some(0) if game_state.rps_winner.is_none() => (game_state.player1_rps_choice, None),
        Some(_) if game_state.rps_winner.is_none() => (None, game_state.player2_rps_choice),
        _ => (game_state.player1_rps_choice, game_state.player2_rps_choice),
    };

    HttpResponse::Ok().json(GameStateDelta {
        frame_id: current_frame,
        phase: if phase_changed { Some(game_state.current_phase.clone()) } else { None },
        active_player: Some(game_state.active_player_index()),
        rps_winner: game_state.rps_winner,
        player1_rps_choice,
        player2_rps_choice,
        pending_choice: display.pending_choice.clone(),
        legal_actions: None,
        executed_action,
        rng_results: None,
    })
}

async fn get_status(data: web::Data<AppState>) -> impl Responder {
    let members = data.card_database.cards.len();
    HttpResponse::Ok().json(serde_json::json!({
        "status": "rust_server",
        "members": members,
        "lives": 0,
        "instance_id": 1
    }))
}

/// Prometheus-compatible metrics endpoint
async fn get_metrics(data: web::Data<AppState>) -> impl Responder {
    let rooms = lock_recover(&data.rooms);
    let total_rooms = rooms.len();
    let active_rooms = rooms.values().filter(|r| r.game_state.is_some()).count();
    let total_sessions: usize = rooms.values().map(|r| r.sessions.len()).sum();
    
    let frame_counter = *lock_recover(&data.frame_counter);
    
    let mut output = String::new();
    output.push_str(&format!("rabuka_total_rooms {}\n", total_rooms));
    output.push_str(&format!("rabuka_active_rooms {}\n", active_rooms));
    output.push_str(&format!("rabuka_total_sessions {}\n", total_sessions));
    output.push_str(&format!("rabuka_frame_counter {}\n", frame_counter));
    output.push_str(&format!("rabuka_card_database_size {}\n", data.card_database.cards.len()));
    
    HttpResponse::Ok()
        .content_type("text/plain; version=0.0.4; charset=utf-8")
        .body(output)
}

async fn health_check() -> impl Responder {
    HttpResponse::Ok().json(serde_json::json!({ "status": "ok" }))
}

async fn set_ui_config(
    data: web::Data<AppState>,
    req: web::Json<SetUiConfigRequest>,
) -> impl Responder {
    let mut ui_config = lock_recover(&data.ui_config);

    if let Some(lang) = &req.current_lang {
        // Unknown codes are ignored (previous value kept) instead of
        // stored — the frontend only understands "jp" | "en".
        if let Some(parsed) = crate::game::language::Lang::from_code(lang) {
            ui_config.current_lang = parsed;
        }
    }
    if let Some(perspective) = req.perspective_player {
        ui_config.perspective_player = perspective;
    }
    if let Some(turn) = req.selected_turn {
        ui_config.selected_turn = turn;
    }
    if let Some(perf) = req.selected_perf_turn {
        ui_config.selected_perf_turn = perf;
    }
    if let Some(abilities) = req.show_friendly_abilities {
        ui_config.show_friendly_abilities = abilities;
    }
    if let Some(hotseat) = req.hotseat_mode {
        ui_config.hotseat_mode = hotseat;
    }
    if let Some(replay) = req.replay_mode {
        ui_config.replay_mode = replay;
    }

    HttpResponse::Ok().json(serde_json::json!({"success": true, "ui_config": &*ui_config}))
}

async fn set_ai(_data: web::Data<AppState>, _req: web::Json<serde_json::Value>) -> impl Responder {
    // Placeholder for AI mode setting

    HttpResponse::Ok().json(serde_json::json!({

        "success": true

    }))
}

fn pvp_mode_for_room(data: &AppState, room_id: Option<&str>) -> bool {
    room_id.is_some_and(|rid| {
        data.rooms
            .lock()
            .ok()
            .and_then(|rooms| rooms.get(rid).map(|r| r.mode == "pvp"))
            .unwrap_or(false)
    })
}

/// Undo/redo rewind the SHARED game state, so in a room with sessions only a
/// participant may call them. Rooms without sessions (sandbox / local play) and
/// requests without a room id keep the old behaviour.
fn authorize_room_participant(
    data: &AppState,
    req: &actix_web::HttpRequest,
    room_id: Option<&str>,
) -> Result<(), HttpResponse> {
    let Some(rid) = room_id else { return Ok(()) };
    let rooms = lock_recover(&data.rooms);
    let Some(room) = rooms.get(rid) else {
        return Err(HttpResponse::BadRequest().json("Room not found"));
    };
    if room.sessions.is_empty() {
        return Ok(());
    }
    let token = get_session_token_from_req(req);
    match token.and_then(|t| room.sessions.get(&t)) {
        Some(_) => Ok(()),
        None => Err(HttpResponse::Forbidden()
            .json("Only a participant in this room may undo/redo")),
    }
}

async fn undo(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let undo_room_id = get_room_id_from_req(&req);
    if let Err(refusal) = authorize_room_participant(&data, &req, undo_room_id.as_deref()) {
        return refusal;
    }
    let snapshot = if let Some(ref rid) = undo_room_id {
        let mut rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get_mut(rid) {
            room.history
                .pop()
                .ok_or_else(|| HttpResponse::BadRequest().json("No history to undo"))
        } else {
            return HttpResponse::BadRequest().json("Room not found");
        }
    } else {
        data.history
            .lock_recover()
            .pop()
            .ok_or_else(|| HttpResponse::BadRequest().json("No history to undo"))
    };
    let snapshot = match snapshot {
        Ok(s) => s,
        Err(e) => return e,
    };
    // Drop the review entry of the move being undone - the NEWEST entry of
    // THIS room, not the newest overall (the log is shared by every room).
    {
        let mut log = lock_recover(&data.review_log);
        match undo_room_id {
            Some(ref rid) => {
                if let Some(pos) = log
                    .iter()
                    .rposition(|e| e.room_id.as_deref() == Some(rid.as_str()))
                {
                    log.remove(pos);
                }
            }
            None => {
                log.pop();
            }
        }
    }
    let gs_arc = resolve_game_state_arc(&data, &req);
    let mut game_state = lock_state!(gs_arc, write);
    let is_pvp = pvp_mode_for_room(&data, undo_room_id.as_deref());
    if let Some(ref rid) = undo_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.future.push(game_state.clone());
            }
        }
    } else {
        lock_recover(&data.future).push(game_state.clone());
    }
    *game_state = snapshot;

    if !is_pvp {
        if let Err(e) = settle_single_player_state(&mut game_state) {
            log::debug!("Single-player settle error after undo: {}", e);
        }
    }
    invalidate_actions(&data, undo_room_id.as_deref());
    if let Some(ref rid) = undo_room_id {
        notify_room_clients(&data, rid);
    }
    // Update frame counter so polling clients detect the change
    if let Some(ref rid) = undo_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.frame_counter += 1;
                room.last_active = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
            }
        }
    } else if let Ok(mut fc) = data.frame_counter.lock() {
        *fc += 1;
    }
    let display = crate::display::game_state_to_display(&game_state);
    drop(game_state);
    let ui_config = lock_recover(&data.ui_config).clone();
    HttpResponse::Ok().json(GameStateResponse {
        game_state: display,
        legal_actions: None,
        ui_config: Some(ui_config),
        ai_turn: None,
    })
}

async fn redo(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let redo_room_id = get_room_id_from_req(&req);
    if let Err(refusal) = authorize_room_participant(&data, &req, redo_room_id.as_deref()) {
        return refusal;
    }
    let snapshot = if let Some(ref rid) = redo_room_id {
        let mut rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get_mut(rid) {
            room.future
                .pop()
                .ok_or_else(|| HttpResponse::BadRequest().json("No future to redo"))
        } else {
            return HttpResponse::BadRequest().json("Room not found");
        }
    } else {
        data.future
            .lock_recover()
            .pop()
            .ok_or_else(|| HttpResponse::BadRequest().json("No future to redo"))
    };
    let snapshot = match snapshot {
        Ok(s) => s,
        Err(e) => return e,
    };
    let gs_arc = resolve_game_state_arc(&data, &req);
    let mut game_state = lock_state!(gs_arc, write);
    let is_pvp = pvp_mode_for_room(&data, redo_room_id.as_deref());
    if let Some(ref rid) = redo_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.history.push(game_state.clone());
            }
        }
    } else {
        lock_recover(&data.history).push(game_state.clone());
    }
    *game_state = snapshot;

    if !is_pvp {
        if let Err(e) = settle_single_player_state(&mut game_state) {
            log::debug!("Single-player settle error after redo: {}", e);
        }
    }
    invalidate_actions(&data, redo_room_id.as_deref());
    if let Some(ref rid) = redo_room_id {
        notify_room_clients(&data, rid);
    }
    // Update frame counter so polling clients detect the change
    if let Some(ref rid) = redo_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.frame_counter += 1;
                room.last_active = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
            }
        }
    } else if let Ok(mut fc) = data.frame_counter.lock() {
        *fc += 1;
    }
    let display = crate::display::game_state_to_display(&game_state);
    drop(game_state);
    let ui_config = lock_recover(&data.ui_config).clone();
    HttpResponse::Ok().json(GameStateResponse {
        game_state: display,
        legal_actions: None,
        ui_config: Some(ui_config),
        ai_turn: None,
    })
}

// E5 (POST_TECH_DEBT): debug/exec endpoints compile out of prod builds
// (feature `server_debug`); routes stay registered and answer 403.
#[cfg(not(feature = "server_debug"))]
async fn exec_code(
    _data: web::Data<AppState>,
    _req: web::Json<ExecCodeRequest>,
    _http_req: actix_web::HttpRequest,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_rewind(
    _data: web::Data<AppState>,
    _req: actix_web::HttpRequest,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_redo(
    _data: web::Data<AppState>,
    _req: actix_web::HttpRequest,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_snapshot(
    _data: web::Data<AppState>,
    _http_req: actix_web::HttpRequest,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_frames(_data: web::Data<AppState>) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_dump_frames(_data: web::Data<AppState>) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn bot_eval(
    _data: web::Data<AppState>,
    _http_req: actix_web::HttpRequest,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn debug_conditions(_data: web::Data<AppState>) -> impl Responder {
    HttpResponse::Forbidden().finish()
}
#[cfg(not(feature = "server_debug"))]
async fn import_game(
    _data: web::Data<AppState>,
    _req: web::Json<serde_json::Value>,
) -> impl Responder {
    HttpResponse::Forbidden().finish()
}

#[cfg(feature = "server_debug")]
async fn exec_code(
    data: web::Data<AppState>,
    req: web::Json<ExecCodeRequest>,
    http_req: actix_web::HttpRequest,
) -> impl Responder {
    let gs_arc = resolve_game_state_arc(&data, &http_req);
    let mut game_state = lock_state!(gs_arc, write);
    let code = &req.code;

    // Parse key=value pairs from Rust-like code
    fn parse_param(code: &str, key: &str) -> Option<String> {
        for segment in code.split(';') {
            let seg = segment.trim();
            // handle "let key = value" and "key=value" formats
            let without_let = if let Some(rest) = seg.strip_prefix("let ") {
                rest
            } else {
                seg
            };
            if let Some(eq_pos) = without_let.find('=') {
                let k = without_let[..eq_pos].trim().to_lowercase();
                if k == key {
                    let v = without_let[eq_pos + 1..]
                        .trim()
                        .trim_matches('"')
                        .to_string();
                    return Some(v);
                }
            }
        }
        None
    }

    let player_idx: usize = parse_param(code, "player_idx")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    macro_rules! with_player {
        ($p:ident, $body:block) => {
            let $p = if player_idx == 0 {
                &mut game_state.player1
            } else {
                &mut game_state.player2
            };
            $body
        };
    }

    let amount: u8 = parse_param(code, "amount")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);

    if code.contains("draw_energy") {
        with_player!(p, {
            for _ in 0..amount {
                let _ = p.draw_energy();
            }
        });
    }

    if code.contains("add_card") && code.contains("card_no") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                p.hand.add_card(card_id);
            });
        }
    }

    if code.contains("draw_card") {
        for _ in 0..amount {
            with_player!(p, {
                if let Some(cid) = p.main_deck.draw() {
                    p.hand.add_card(cid);
                }
            });
        }
    }

    if code.contains("clear_hand") {
        with_player!(p, {
            let cards: Vec<i16> = p.hand.take_all().into_iter().collect();
            for cid in cards {
                p.waitroom.add_card(cid);
            }
        });
    }

    if code.contains("force_win") {
        let p = &mut game_state.player1;
        if let Some(cid) = p.live_card_zone.cards.first().copied() {
            if cid >= 0 {
                for _ in 0..3 {
                    p.success_live_card_zone.add_card(cid);
                }
            }
        }
    }

    if code.contains("reshuffle_deck") {
        with_player!(p, {
            p.main_deck.shuffle();
        });
    }

    if code.contains("add_live_to_zone") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                p.live_card_zone.add_card(card_id);
            });
        }
    }

    if code.contains("add_stage") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                for slot in 0..3 {
                    if p.stage.stage[slot] == -1 {
                        p.stage.set_slot(slot, card_id);
                        break;
                    }
                }
            });
        }
    }

    if code.contains("negative_energy") {
        with_player!(p, {
            if let Some(cid) = p.energy_zone.pop_back() {
                p.energy_deck.add_card(cid);
                p.energy_zone.set_active_count(
                    p.energy_zone.active_count().min(p.energy_zone.cards.len() as u8),
                );
            }
        });
    }

    if code.contains("to_success") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                p.success_live_card_zone.add_card(card_id);
            });
        }
    }

    if code.contains("remove_success") {
        with_player!(p, {
            p.success_live_card_zone.clear();
        });
        game_state.recalculate_constants();
    }

    if code.contains("to_discard") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                p.waitroom.add_card(card_id);
            });
        }
    }

    if code.contains("add_to_deck_top") {
        let card_no = parse_param(code, "card_no").unwrap_or_default();
        if let Some(card_id) = game_state.card_database.get_card_id(&card_no) {
            with_player!(p, {
                p.main_deck.add_to_top(card_id);
            });
        }
    }

    let exec_room_id = get_room_id_from_req(&http_req);
    // Push snapshot to history so exec_code can be undone like any other action
    if let Some(ref rid) = exec_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.history.push(game_state.clone());
                room.future.clear();
                room.actions_dirty = true;
                room.frame_counter += 1;
            }
        }
    } else {
        lock_recover(&data.history).push(game_state.clone());
        lock_recover(&data.future).clear();
        if let Ok(mut fc) = data.frame_counter.lock() {
            *fc += 1;
        }
    }
    if let Some(rid) = exec_room_id.as_ref() {
        notify_room_clients(&data, rid);
    }
    ensure_actions(&data, &game_state, exec_room_id.as_deref());
    let display = crate::display::game_state_to_display(&game_state);
    let actions = read_actions(&data, exec_room_id.as_deref());
    let mut response = serde_json::to_value(display).unwrap_or_default();
    response["legal_actions"] =
        serde_json::to_value(&actions).unwrap_or(serde_json::Value::Array(vec![]));

    HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "state": response
    }))
}

#[cfg(feature = "server_debug")]
async fn debug_rewind(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let rewind_room_id = get_room_id_from_req(&req);
    let snapshot = if let Some(ref rid) = rewind_room_id {
        let mut rooms = lock_recover(&data.rooms);
        rooms.get_mut(rid).and_then(|r| r.history.pop())
    } else {
        lock_recover(&data.history).pop()
    };
    let snapshot = match snapshot {
        Some(s) => s,
        None => {
            return HttpResponse::BadRequest()
                .json(serde_json::json!({"success": false, "error": "No history"}))
        }
    };
    let gs_arc = resolve_game_state_arc(&data, &req);
    let mut game_state = lock_state!(gs_arc, write);
    if let Some(ref rid) = rewind_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.future.push(game_state.clone());
            }
        }
    } else {
        lock_recover(&data.future).push(game_state.clone());
    }
    *game_state = snapshot;
    invalidate_actions(&data, rewind_room_id.as_deref());
    HttpResponse::Ok().json(serde_json::json!({"success": true}))
}

#[cfg(feature = "server_debug")]
async fn debug_redo(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    let redo_room_id = get_room_id_from_req(&req);
    let snapshot = if let Some(ref rid) = redo_room_id {
        let mut rooms = lock_recover(&data.rooms);
        rooms.get_mut(rid).and_then(|r| r.future.pop())
    } else {
        lock_recover(&data.future).pop()
    };
    let snapshot = match snapshot {
        Some(s) => s,
        None => {
            return HttpResponse::BadRequest()
                .json(serde_json::json!({"success": false, "error": "No future"}))
        }
    };
    let gs_arc = resolve_game_state_arc(&data, &req);
    let mut game_state = lock_state!(gs_arc, write);
    if let Some(ref rid) = redo_room_id {
        if let Ok(mut rooms) = data.rooms.lock() {
            if let Some(room) = rooms.get_mut(rid) {
                room.history.push(game_state.clone());
            }
        }
    } else {
        lock_recover(&data.history).push(game_state.clone());
    }
    *game_state = snapshot;
    HttpResponse::Ok().json(serde_json::json!({"success": true}))
}

/// GET /api/debug/snapshot and /api/debug/dump_state — the full display
/// snapshot. Two URLs, one handler: the two names are used interchangeably by
/// the web UI and the replay tools, and they were byte-identical.
#[cfg(feature = "server_debug")]
async fn debug_snapshot(
    data: web::Data<AppState>,
    http_req: actix_web::HttpRequest,
) -> impl Responder {
    let gs_arc = resolve_game_state_arc(&data, &http_req);
    let game_state = lock_state!(gs_arc, read);
    let display = crate::display::game_state_to_display(&game_state);
    HttpResponse::Ok().json(serde_json::json!({"success": true, "state": display}))
}

/// GET /api/debug/frames — lightweight frame index
/// Returns frame metadata (no card IDs), suitable for UI counter display.
#[cfg(feature = "server_debug")]
async fn debug_frames(data: web::Data<AppState>) -> impl Responder {
    let frames = lock_recover(&data.frame_history);
    let current = frames.len().saturating_sub(1);
    let index: Vec<serde_json::Value> = frames
        .iter()
        .map(|f| {
            serde_json::json!({
                "frame": f.frame,
                "turn": f.turn,
                "phase": f.phase,
                "active_player": f.active_player,
                "label": f.label,
                "current": f.frame == current as u64,
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "current_frame": current,
        "total_frames": frames.len(),
        "frames": index,
    }))
}

/// GET /api/debug/dump_frames — download all frame snapshots as JSON
#[cfg(feature = "server_debug")]
async fn debug_dump_frames(data: web::Data<AppState>) -> impl Responder {
    let frames = lock_recover(&data.frame_history);
    HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "total_frames": frames.len(),
        "frames": *frames,
    }))
}

/// Every condition one card's abilities carry, as
/// (ability_index, field_name, condition).
///
/// A condition can sit in three places on an effect — directly on it, or on
/// the compound as an alternative or a result — and this endpoint reports all
/// three by name, so the three are the vocabulary here rather than three
/// ad-hoc pushes at the call site.
#[cfg(feature = "server_debug")]
fn conditions_on_card(card: &Card) -> Vec<(usize, &'static str, Arc<crate::card::Condition>)> {
    let mut found = Vec::new();
    for (ability_idx, ar) in card.abilities.iter().enumerate() {
        // `effect` is a Box; bind by reference so the resolved ability can
        // still drop at end of iteration. Borrow via the cache peek — this
        // is a debug endpoint, but the peek costs nothing extra.
        let ability_owned;
        let resolved = crate::resolve_ability!(ar, ability_owned);
        let Some(effect) = resolved.effect.as_ref() else {
            continue;
        };
        if let Some(c) = effect.condition.clone() {
            found.push((ability_idx, "condition", c));
        }
        // `alternative_condition()` / `result_condition()` borrow the `Arc` out
        // of the compound branch (`Option<&Arc<Condition>>`), so the collected
        // tuple needs `cloned()` — a plain `.clone()` on the Option copies the
        // REFERENCE, not the condition behind it.
        if let Some(c) = effect.alternative_condition().cloned() {
            found.push((ability_idx, "alternative_condition", c));
        }
        if let Some(c) = effect.result_condition().cloned() {
            found.push((ability_idx, "result_condition", c));
        }
    }
    found
}

/// Read-only Quackle/Stockfish-style `v15` move evaluation for the current position.
#[cfg(feature = "server_debug")]
async fn bot_eval(data: web::Data<AppState>, http_req: actix_web::HttpRequest) -> impl Responder {
    let gs_arc = resolve_game_state_arc(&data, &http_req);
    let gs_clone = {
        let game_state = lock_state!(gs_arc, read);
        game_state.sim_clone()
    };
    let analysis = crate::bot::solver::analyze::analyze_position(&gs_clone);
    HttpResponse::Ok().json(analysis)
}

/// Post-game / live blunder review summary for all graded moves in the current game.
async fn bot_review(data: web::Data<AppState>) -> impl Responder {
    let entries: Vec<crate::bot::solver::analyze::MoveReviewEntry> = lock_recover(&data.review_log)
        .iter()
        .map(|e| e.entry.clone())
        .collect();
    let summary = crate::bot::solver::analyze::summarize_review(&entries);
    HttpResponse::Ok().json(summary)
}

/// Clear the move review log manually.
async fn bot_review_clear(data: web::Data<AppState>) -> impl Responder {
    lock_recover(&data.review_log).clear();
    HttpResponse::Ok().json(serde_json::json!({ "ok": true }))
}

#[cfg(feature = "server_debug")]
async fn debug_conditions(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
) -> impl Responder {
    // The ROOM's game in room mode: `data.game_state` is only the
    // single-player default, while every other per-game handler reaches the
    // live state through `resolve_game_state_arc`. The client already sends
    // X-Room-ID for this endpoint.
    let gs_arc = resolve_game_state_arc(&data, &req);
    let game_state = lock_state!(gs_arc, read);
    let mut results = Vec::new();

    let card_db = &game_state.card_database;

    for (player_idx, player) in [&game_state.player1, &game_state.player2]
        .iter()
        .enumerate()
    {
        let zone_defs: [(&str, &[i16]); 6] = [
            ("stage", &player.stage.stage),
            ("hand", &player.hand.cards),
            ("energy", &player.energy_zone.cards),
            ("waitroom", &player.waitroom.cards),
            ("live_zone", &player.live_card_zone.cards),
            ("success_live_zone", &player.success_live_card_zone.cards),
        ];

        for &(zone_name, cards) in &zone_defs {
            for &card_id in cards {
                if card_id < 0 {
                    continue;
                }
                let Some(card) = card_db.get_card(card_id) else {
                    continue;
                };
                for (ability_idx, field_name, condition) in conditions_on_card(card) {
                    results.push((
                        player_idx,
                        zone_name,
                        card_id,
                        card.name.to_string(),
                        ability_idx,
                        field_name,
                        condition,
                    ));
                }
            }
        }
    }

    let ctx = crate::ability::condition::ConditionContext::new(&game_state);

    let evaluated: Vec<serde_json::Value> = results
        .into_iter()
        .map(
            |(player_idx, zone_name, card_id, card_name, ability_idx, field_name, condition)| {
                let (result, actual_value) = ctx.evaluate_condition_debug(&condition);

                serde_json::json!({
                    "player": player_idx,
                    "zone": zone_name,
                    "card_id": card_id,
                    "card_name": card_name,
                    "ability_index": ability_idx,
                    "field": field_name,
                    "condition_type": condition.condition_type().map(|ct| ct.to_str()),
                    "condition_text": condition.get_text(),
                    "condition_data": serde_json::to_value(&condition).unwrap_or_default(),
                    "result": result,
                    "actual_value": actual_value,
                })
            },
        )
        .collect();

    HttpResponse::Ok().json(serde_json::json!({"success": true, "conditions": evaluated}))
}

async fn export_game(data: web::Data<AppState>) -> impl Responder {
    let game_state = lock_state!(data.game_state, read);
    let display = crate::display::game_state_to_display(&game_state);
    HttpResponse::Ok().json(serde_json::json!({"success": true, "game_state": display}))
}

/// Import game state from JSON (for replay/debug).
///
/// NOT IMPLEMENTED. It used to ignore the payload, wipe the running game to a
/// fresh state and answer `success: true`. Until it actually parses an import
/// it must refuse and leave the game untouched - and it is a debug endpoint,
/// so production builds compile it out (E5 pattern, 403).
#[cfg(feature = "server_debug")]
async fn import_game(
    _data: web::Data<AppState>,
    _req: web::Json<serde_json::Value>,
) -> impl Responder {
    HttpResponse::NotImplemented().json(serde_json::json!({
        "success": false,
        "error": "import_game is not implemented; the running game was left untouched"
    }))
}

fn deck_files() -> Vec<PathBuf> {
    let decks_dir = PathBuf::from("../web_ui/decks");
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&decks_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e == "txt").unwrap_or(false) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn deck_name_from_path(path: &PathBuf) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| {
            s.split('_')
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_uppercase().to_string() + c.as_str())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

fn parse_deck_text(content: &str) -> Vec<String> {
    content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .flat_map(|l| {
            let parts: Vec<&str> = l.split(" x ").collect();
            if parts.len() == 2 {
                let (card_no, quantity) = if let Ok(q) = parts[0].trim().parse::<u8>() {
                    (parts[1].trim().to_string(), q)
                } else if let Ok(q) = parts[1].trim().parse::<u8>() {
                    (parts[0].trim().to_string(), q)
                } else {
                    return Vec::new();
                };
                if card_no.contains('-') {
                    return core::iter::repeat_n(card_no, quantity as usize).collect();
                }
                return Vec::new();
            }
            // Single card per line (quantity = 1)
            let card_no = l.trim();
            if card_no.contains('-') {
                return vec![card_no.to_string()];
            }
            Vec::new()
        })
        .collect()
}

async fn get_decks(_data: web::Data<AppState>) -> impl Responder {
    let decks: Vec<serde_json::Value> = deck_files()
        .into_iter()
        .map(|path| {
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let name = deck_name_from_path(&path);
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let main = parse_deck_text(&content);
            // One parse, the same one that fills `main`: the old ad-hoc
            // " x " split counted only quantity-first lines, so a deck written
            // one card per line reported card_count 0.
            let card_count = main.len();
            serde_json::json!({
                "id": id,
                "name": name,
                "card_count": card_count,
                "content": content,
                "main": main,
                "energy": [],
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "success": true, "decks": decks }))
}

async fn get_random_deck(_data: web::Data<AppState>) -> impl Responder {
    let files = deck_files();
    if files.is_empty() {
        return HttpResponse::NotFound()
            .json(serde_json::json!({ "success": false, "error": "No decks found" }));
    }
    use rand::seq::SliceRandom;
    let chosen = files.choose(&mut rand::thread_rng()).unwrap();
    let content = std::fs::read_to_string(chosen).unwrap_or_default();
    HttpResponse::Ok()
        .json(serde_json::json!({ "success": true, "content": content, "energy": [] }))
}

async fn get_test_deck(_data: web::Data<AppState>) -> impl Responder {
    let path = PathBuf::from("../web_ui/decks/aqours_cup.txt");
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    HttpResponse::Ok().json(serde_json::json!({ "success": true, "content": content }))
}

/// Accept either a JSON array of card numbers or a deck-list string.
fn parse_deck_numbers(req: &serde_json::Value, field: &str) -> Vec<String> {
    if let Some(arr) = req.get(field).and_then(|v| v.as_array()) {
        return arr
            .iter()
            .filter_map(|v| {
                v.as_str()
                    .map(|s| deck_parser::DeckParser::normalize_card_no(s))
            })
            .collect();
    }
    let content = req.get(field).and_then(|v| v.as_str()).unwrap_or("");
    if content.is_empty() {
        Vec::new()
    } else {
        deck_parser::DeckParser::parse_deck_content(content)
    }
}

/// Store a deck in a room's staging area. Returns true when both players
/// have submitted and the room's game state was (re)initialized.
///
/// Lock discipline: `data.rooms` is a non-reentrant std Mutex. The guard is
/// released before `notify_room_clients` runs — notify re-locks `data.rooms`,
/// so calling it under the guard self-deadlocks the worker thread and wedges
/// every later rooms operation behind it.
fn store_room_deck(
    data: &AppState,
    room_id: &str,
    player: i32,
    deck: Vec<String>,
    energy_deck: Vec<String>,
) -> bool {
    let initialized = {
        let mut rooms = lock_recover(&data.rooms);
        let Some(room) = rooms.get_mut(room_id) else {
            log::warn!("[set_deck] room {room_id} not found; deck for player {player} dropped");
            return false;
        };
        let decks = room.custom_decks.get_or_insert_with(HashMap::default);
        decks.insert(
            player,
            CustomDeck {
                main: deck,
                energy: energy_deck,
            },
        );
        if !(decks.contains_key(&0) && decks.contains_key(&1)) {
            log::debug!("[set_deck] room {room_id}: stored deck for player {player}, waiting for opponent");
            return false;
        }
        if !try_init_room_game_state(room, &data) {
            log::warn!("[set_deck] room {room_id}: both decks submitted but game init failed");
            return false;
        }
        log::debug!("[set_deck] room {room_id}: both decks submitted, game initialized");
        true
    };
    // Guard released: now safe to notify (notify re-locks data.rooms).
    notify_room_clients(data, room_id);
    initialized
}

pub async fn set_deck(
    data: web::Data<AppState>,
    req: web::Json<serde_json::Value>,
) -> impl Responder {
    let player = req.get("player").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    // Room IDs are canonicalized to uppercase everywhere else (create,
    // spectate, X-Room-Id header); do the same here so a lowercase body
    // value can't silently miss the room and drop the deck.
    let room_id = req
        .get("room_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_uppercase())
        .filter(|s| !s.is_empty());
    let deck = parse_deck_numbers(&req, "deck");
    let energy_deck = parse_deck_numbers(&req, "energy_deck");

    if deck.is_empty() {
        log::debug!("[set_deck] rejected empty deck (player {player}, room {room_id:?})");
        return HttpResponse::Ok()
            .json(serde_json::json!({ "success": false, "status": "empty_deck" }));
    }

    // Rule 6.1.1 construction check. The validator used to have no production
    // caller, so any illegal deck was accepted by every real entry point.
    // Energy may be omitted (it is auto-filled later), hence the lenient
    // variant when the request carries none.
    {
        let mut all_cards = deck.clone();
        all_cards.extend(energy_deck.iter().cloned());
        let verdict = if energy_deck.is_empty() {
            deck_builder::validate_deck_construction_allow_missing_energy(
                &data.card_database,
                &all_cards,
            )
        } else {
            deck_builder::validate_deck_construction(&data.card_database, &all_cards)
        };
        if let Err(e) = verdict {
            log::debug!("[set_deck] rejected illegal deck: {e}");
            return HttpResponse::Ok().json(serde_json::json!({
                "success": false,
                "status": "illegal_deck",
                "error": e
            }));
        }
    }

    let room_init = match room_id.clone() {
        Some(rid) => store_room_deck(&data, &rid, player, deck, energy_deck),
        // Legacy sandbox mode: global staging consumed by the next init_game.
        None => {
            data.custom_decks.lock_recover().insert(player, deck);
            if !energy_deck.is_empty() {
                data.custom_energy_decks
                    .lock_recover()
                    .insert(player, energy_deck);
            }
            log::debug!("[set_deck] stored global deck for player {player} (no room)");
            false
        }
    };

    HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "status": "ok",
        "room_init": room_init,
        "room_id": room_id
    }))
}

async fn rooms_list(data: web::Data<AppState>) -> impl Responder {
    let rooms = lock_recover(&data.rooms);
    let public_rooms: Vec<serde_json::Value> = rooms
        .values()
        .filter(|r| r.public)
        .map(|r| {
            serde_json::json!({
                "room_id": r.room_id,
                "mode": r.mode,
                "player_count": r.sessions.len(),
                "created_at": r.created_at,
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "success": true, "rooms": public_rooms }))
}

/// Spectator mode: read-only game state for a room (no session required)
async fn rooms_spectate(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
) -> impl Responder {
    let room_id = actix_web::web::Query::<std::collections::HashMap<String, String>>::from_query(req.query_string())
        .ok()
        .and_then(|params| params.get("room_id").cloned())
        .map(|s| s.to_uppercase())
        .filter(|s| !s.is_empty());

    let room_id = match room_id {
        Some(id) => id,
        None => return HttpResponse::BadRequest().json(serde_json::json!({ "success": false, "error": "room_id required" })),
    };

    // Copy out of the room and DROP the rooms guard before taking the
    // game-state lock: the write paths hold game state and then lock rooms
    // (C235), so holding rooms while waiting for gs can deadlock.
    let (gs_arc, room_mode) = {
        let rooms = lock_recover(&data.rooms);
        let room = match rooms.get(&room_id) {
            Some(r) => r,
            None => return HttpResponse::NotFound().json(serde_json::json!({ "success": false, "error": "Room not found" })),
        };
        match &room.game_state {
            Some(gs) => (gs.clone(), room.mode.clone()),
            None => return HttpResponse::Ok().json(serde_json::json!({ "success": false, "error": "Game not started" })),
        }
    };

    let game_state = lock_state!(gs_arc, read);
    let display = crate::display::game_state_to_display(&game_state);
    drop(game_state);

    HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "room_id": room_id,
        "mode": room_mode,
        "game_state": display,
    }))
}

/// Notify all SSE clients in a room that state has changed.
fn notify_room_clients(data: &AppState, room_id: &str) {
    let (frame_id, sender) = {
        let rooms = lock_recover(&data.rooms);
        let room = rooms.get(room_id);
        let broadcasts = lock_recover(&data.room_broadcasts);
        let sender = broadcasts.get(room_id).cloned();
        let frame_id = room.map(|r| r.frame_counter).unwrap_or(0);
        (frame_id, sender)
    };
    if let Some(sender) = sender {
        let count = sender.receiver_count();
        // Send frame_id so clients can request delta
        let _ = sender.send(frame_id);
        log::debug!("[SSE] Notified room {} (frame {}) ({} clients)", room_id, frame_id, count);
    } else {
        log::debug!("[SSE] No broadcast sender for room {}", room_id);
    }
}

/// SSE endpoint: clients connect here to receive push updates when game state changes.
/// Room ID is passed as query param because EventSource doesn't support custom headers.
async fn sse_events(data: web::Data<AppState>, req: actix_web::HttpRequest) -> impl Responder {
    use actix_web::rt::spawn;
    use bytes::Bytes;
    use std::time::Duration;
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::UnboundedReceiverStream;

    let room_id = actix_web::web::Query::<HashMap<String, String>>::from_query(req.query_string())
        .ok()
        .and_then(|params| params.get("room_id").cloned())
        .unwrap_or_default();

    if room_id.is_empty() {
        return HttpResponse::BadRequest().body("Missing room_id");
    }

    // Get or create broadcast sender for this room
    let sender = {
        let mut broadcasts = lock_recover(&data.room_broadcasts);
        broadcasts
            .entry(room_id.clone())
            .or_insert_with(|| {
                let (tx, _) = tokio::sync::broadcast::channel::<u64>(32);
                tx
            })
            .clone()
    };

    log::debug!("[SSE] Client connected to room {}", room_id);

    let mut rx = sender.subscribe();
    let (tx, rx_stream) = mpsc::unbounded_channel::<Result<Bytes, actix_web::Error>>();

    // Clone data Arc for cleanup on disconnect
    let cleanup_data = data.clone();
    let cleanup_room_id = room_id.clone();

    // Spawn task: listen for broadcast events + heartbeat every 30s
    spawn(async move {
        tx.send(Ok(Bytes::from("data: connected\n\n"))).ok();
        loop {
            tokio::select! {
                frame_id = rx.recv() => {
                    match frame_id {
                        Ok(fid) => {
                            let msg = format!("data: update {}\n\n", fid);
                            if tx.send(Ok(Bytes::from(msg))).is_err() {
                                break;
                            }
                        }
                        Err(_) => break, // channel closed
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(30)) => {
                    if tx.send(Ok(Bytes::from(": heartbeat\n\n"))).is_err() {
                        break;
                    }
                }
            }
        }
        // Client disconnected — clean up rooms with no remaining sessions
        let mut rooms = lock_recover(&cleanup_data.rooms);
        if let Some(room) = rooms.get(&cleanup_room_id) {
            if room.sessions.is_empty() {
                rooms.remove(&cleanup_room_id);
                log::debug!("[SSE] Room {} cleaned up (no sessions)", cleanup_room_id);
            }
        }
        // Client disconnected. Drop THIS connection's receiver first, then
        // remove the room's sender only when nobody else is subscribed:
        // removing it unconditionally closed every other client's stream.
        drop(rx);
        let mut broadcasts = lock_recover(&cleanup_data.room_broadcasts);
        if broadcasts
            .get(&cleanup_room_id)
            .is_some_and(|sender| sender.receiver_count() == 0)
        {
            broadcasts.remove(&cleanup_room_id);
        }
    });

    HttpResponse::Ok()
        .insert_header(("Content-Type", "text/event-stream"))
        .insert_header(("Cache-Control", "no-cache"))
        .insert_header(("Connection", "keep-alive"))
        .streaming(UnboundedReceiverStream::new(rx_stream))
}

async fn get_card_registry(data: web::Data<AppState>) -> impl Responder {
    HttpResponse::Ok().json(&*data.card_registry)
}

/// Initialize a room's game state once both PVP players have submitted decks.
fn try_init_room_game_state(room: &mut Room, data: &AppState) -> bool {
    let decks = match room.custom_decks.as_ref() {
        Some(d) => d,
        None => return false,
    };
    if !decks.contains_key(&0) || !decks.contains_key(&1) {
        return false;
    }
    let p0_deck = &decks[&0];
    let p1_deck = &decks[&1];

    let card_numbers1 = p0_deck.main.clone();
    let card_numbers2 = p1_deck.main.clone();
    let energy_nos1 = p0_deck.energy.clone();
    let energy_nos2 = p1_deck.energy.clone();

    let mut card_database = data.card_database.clone();

    // C6: fresh entropy per match so consecutive rooms served by this
    // worker thread cannot be predicted from the previous stream.
    crate::rng::seed(crate::rng::entropy_seed());
    let mut player1_deck = match deck_builder::DeckBuilder::build_deck_from_database(
        &mut card_database,
        card_numbers1,
    ) {
        Ok(mut deck) => {
            deck.shuffle_main_deck();
            deck.shuffle_energy_deck();
            deck
        }
        Err(e) => {
            log::debug!("Room init: failed to build deck for p1: {}", e);
            return false;
        }
    };
    let mut player2_deck = match deck_builder::DeckBuilder::build_deck_from_database(
        &mut card_database,
        card_numbers2,
    ) {
        Ok(mut deck) => {
            deck.shuffle_main_deck();
            deck.shuffle_energy_deck();
            deck
        }
        Err(e) => {
            log::debug!("Room init: failed to build deck for p2: {}", e);
            return false;
        }
    };
    for eid in &energy_nos1 {
        if let Some(tid) = card_database.get_card_id(eid) {
            let cid = Arc::make_mut(&mut card_database).create_copy(tid);
            player1_deck.energy_deck.push_back(cid);
        }
    }
    for eid in &energy_nos2 {
        if let Some(tid) = card_database.get_card_id(eid) {
            let cid = Arc::make_mut(&mut card_database).create_copy(tid);
            player2_deck.energy_deck.push_back(cid);
        }
    }
    let _ = deck_builder::DeckBuilder::add_default_energy_cards_from_database(
        &mut player1_deck,
        &mut card_database,
    );
    let _ = deck_builder::DeckBuilder::add_default_energy_cards_from_database(
        &mut player2_deck,
        &mut card_database,
    );

    let mut p1 = Player::new("p1".to_string(), "Player 1".to_string(), true);
    let mut p2 = Player::new("p2".to_string(), "Player 2".to_string(), false);
    p1.set_main_deck(player1_deck.main_deck);
    p1.set_energy_deck(player1_deck.energy_deck);
    p2.set_main_deck(player2_deck.main_deck);
    p2.set_energy_deck(player2_deck.energy_deck);

    let mut game_state = GameState::new(p1, p2, card_database);
    crate::game_setup::setup_game(&mut game_state);
    room.game_state = Some(Arc::new(RwLock::new(game_state)));
    room.actions_dirty = true;
    true
}

pub async fn rooms_create(
    data: web::Data<AppState>,
    req: web::Json<CreateRoomRequest>,
) -> impl Responder {
    // Skip card database loading for now to avoid deserialization errors

    log::debug!("rooms_create called");

    let room_id: String = (0..4)
        .map(|_| {
            let idx = rand::thread_rng().gen_range(0..26);
            (b'A' + idx) as char
        })
        .collect();

    let mode = req
        .mode
        .clone()
        .unwrap_or_else(|| "sandbox".to_string().into());
    // pve mode aliases to sandbox gameplay but preserves the mode string
    // so the frontend can distinguish vs AI from sandbox

    let public = req.public.unwrap_or(false);

    let username = req.username.clone();

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // Build custom decks if provided

    let mut custom_decks: Option<HashMap<i32, CustomDeck>> = None;

    if req.p0_deck.is_some() || req.p1_deck.is_some() {
        let mut decks = HashMap::default();

        if let Some(p0_deck) = req.p0_deck.clone() {
            decks.insert(
                0,
                CustomDeck {
                    main: p0_deck,

                    energy: req.p0_energy.clone().unwrap_or_default(),
                },
            );
        }

        if let Some(p1_deck) = req.p1_deck.clone() {
            decks.insert(
                1,
                CustomDeck {
                    main: p1_deck,

                    energy: req.p1_energy.clone().unwrap_or_default(),
                },
            );
        }

        custom_decks = Some(decks);
    }

    // For PVP rooms, delay game init until both decks are submitted.
    // For sandbox mode, init game state immediately.
    let is_ai_game = req.is_ai.unwrap_or(false);
    let room_game_state: Option<Arc<RwLock<GameState>>> = if mode == "pvp" && !is_ai_game {
        None
    } else {
        let card_database = data.card_database.clone();
        let player1 = Player::new("p1".to_string(), "Player 1".to_string(), true);
        let player2 = Player::new("p2".to_string(), "Player 2".to_string(), false);
        let mut fresh_game_state = GameState::new(player1, player2, card_database);
        crate::game_setup::setup_game(&mut fresh_game_state);
        log::debug!(
            "Fresh room game state initialized with phase: {:?}",
            fresh_game_state.current_phase
        );
        Some(Arc::new(RwLock::new(fresh_game_state)))
    };

    let room = Room {
        room_id: room_id.clone(),

        mode: mode.clone(),

        public,

        is_ai_room: is_ai_game,

        ai_policy: req
            .ai_policy
            .clone()
            .unwrap_or_else(|| crate::bot::registry::BotKind::V15.name().to_string()),

        created_at: now,

        last_active: now,

        sessions: HashMap::default(),

        usernames: HashMap::default(),

        custom_decks,

        game_state: room_game_state,
        history: Vec::new(),
        future: Vec::new(),
        frame_counter: 0,
        frame_history: Vec::new(),
        cached_actions: Vec::new(),
        actions_dirty: true,
        recording: false,
        recording_data: Vec::new(),
        recording_before: Vec::new(),
        recording_action: None,
    };

    log::debug!("Inserting room with ID: {}", room_id);

    {
        let mut rooms = lock_recover(&data.rooms);

        rooms.insert(room_id.clone(), room);

        log::debug!("Room inserted, total rooms: {}", rooms.len());

        // Explicitly drop the lock to ensure room is stored

        drop(rooms);

        log::debug!("Room lock dropped, room should be stored");
    }

    // Auto-join creator

    let session_id = Uuid::new_v4().to_string();

    let player_id = 0; // Creator always gets player 0

    let ai_session_id;

    {
        let mut rooms = lock_recover(&data.rooms);

        if let Some(room) = rooms.get_mut(&room_id) {
            room.sessions.insert(
                session_id.clone(),
                RoomSession {
                    session_id: session_id.clone(),

                    player_id,

                    username: username.clone(),
                },
            );

            if is_ai_game {
                ai_session_id = Uuid::new_v4().to_string();
                room.sessions.insert(
                    ai_session_id.clone(),
                    RoomSession {
                        session_id: ai_session_id.clone(),
                        player_id: 1,
                        username: Some("AI".to_string()),
                    },
                );
            } else {
                ai_session_id = String::new();
            }

            if let Some(name) = username {
                room.usernames.insert(player_id, name);
            }

            room.last_active = now;
        } else {
            ai_session_id = String::new();
        }
    }

    let mut response = serde_json::json!({
        "success": true,
        "room_id": room_id,
        "mode": mode,
        "session": {
            "session_id": session_id,
            "player_id": player_id
        }
    });

    if is_ai_game {
        response["ai_session"] = serde_json::json!({
            "session_id": ai_session_id,
            "player_id": 1
        });
    }

    HttpResponse::Ok().json(response)
}

pub async fn rooms_join(
    data: web::Data<AppState>,
    req: web::Json<JoinRoomRequest>,
) -> impl Responder {
    let room_id = req.room_id.to_uppercase();

    let username = req.username.clone();

    let session_id = Uuid::new_v4().to_string();

    let mut player_id = -1;

    {
        let mut rooms = lock_recover(&data.rooms);

        if let Some(room) = rooms.get_mut(&room_id) {
            // Check for recovery by username

            if let Some(name) = &username {
                for (pid, existing_name) in &room.usernames {
                    if existing_name == name {
                        player_id = *pid;

                        room.sessions.insert(
                            session_id.clone(),
                            RoomSession {
                                session_id: session_id.clone(),

                                player_id,

                                username: Some(name.clone()),
                            },
                        );

                        room.last_active = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_secs();

                        return HttpResponse::Ok().json(serde_json::json!({

                            "success": true,

                            "room_id": room_id,

                            "mode": room.mode,

                            "session": {

                                "session_id": session_id,

                                "player_id": player_id

                            },

                            "recovered": true

                        }));
                    }
                }
            }

            // Assign new player

            let taken_pids: HashSet<i32> = room.sessions.values().map(|s| s.player_id).collect();

            if !taken_pids.contains(&0) {
                player_id = 0;
            } else if !taken_pids.contains(&1) {
                player_id = 1;
            }

            if player_id >= 0 {
                room.sessions.insert(
                    session_id.clone(),
                    RoomSession {
                        session_id: session_id.clone(),

                        player_id,

                        username: username.clone(),
                    },
                );

                if let Some(name) = username {
                    room.usernames.insert(player_id, name);
                }

                room.last_active = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
            }
        } else {
            return HttpResponse::NotFound().json(serde_json::json!({

                "success": false,

                "error": "Room not found"

            }));
        }
    }

    if player_id < 0 {
        return HttpResponse::BadRequest().json(serde_json::json!({

            "success": false,

            "error": "Room is full"

        }));
    }

    let mode = {
        let rooms = lock_recover(&data.rooms);

        rooms
            .get(&room_id)
            .map(|r| r.mode.clone())
            .unwrap_or_else(|| "sandbox".to_string().into())
    };

    HttpResponse::Ok().json(serde_json::json!({

        "success": true,

        "room_id": room_id,

        "mode": mode,

        "session": {

            "session_id": session_id,

            "player_id": player_id

        }

    }))
}

pub async fn rooms_leave(
    data: web::Data<AppState>,
    req: web::Json<serde_json::Value>,
    http_req: actix_web::HttpRequest,
) -> impl Responder {
    // Try body first, fallback to headers
    let room_id = req
        .get("room_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_uppercase())
        .or_else(|| get_room_id_from_req(&http_req));

    let room_id = match room_id {
        Some(id) if !id.is_empty() => id,
        _ => {
            return HttpResponse::BadRequest().json(serde_json::json!({
                "success": false,
                "error": "Room ID required"
            }))
        }
    };

    // Remove the session from the room (but keep room for other players)
    {
        let mut rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get_mut(&room_id) {
            // Try to get session_id from request body
            let session_id = req
                .get("session_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if let Some(sid) = session_id {
                room.sessions.remove(&sid);
                log::debug!("[Room] Session {} left room {}", sid, room_id);
            }
            // Notify other SSE clients
            let broadcasts = lock_recover(&data.room_broadcasts);
            if let Some(sender) = broadcasts.get(&room_id) {
                let frame_id = room.frame_counter;
                let _ = sender.send(frame_id);
                log::debug!("[SSE] Room {} notified of leave (frame {})", room_id, frame_id);
            }
            // Only destroy room if no sessions remain
            if room.sessions.is_empty() {
                rooms.remove(&room_id);
                {
                    let mut broadcasts = lock_recover(&data.room_broadcasts);
                    broadcasts.remove(&room_id);
                }
                log::debug!("[Room] Room {} destroyed (empty)", room_id);
            }
        }
    }

    HttpResponse::Ok().json(serde_json::json!({"success": true}))
}

// WebSocket relay for WASM P2P
async fn ws_relay(
    data: web::Data<AppState>,
    req: actix_web::HttpRequest,
    stream: web::Payload,
) -> impl Responder {
    let room_id = get_room_id_from_req(&req)
        .unwrap_or_else(|| {
            req.match_info()
                .get("room_id")
                .map(|s| s.to_uppercase())
                .unwrap_or_default()
        });
    
    if room_id.is_empty() {
        return HttpResponse::BadRequest().body("Room ID required");
    }

    let session_id = get_session_token_from_req(&req)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let relay_addr = data.relay_addr.clone();
    
    ws::start(
        WsRelaySession {
            room_id: room_id.clone(),
            session_id: session_id.clone(),
            addr: relay_addr,
        },
        &req,
        stream,
    ).expect("Failed to start WebSocket")
}

async fn init_game(
    data: web::Data<AppState>,
    req: Option<web::Json<InitGameRequest>>,
    http_req: actix_web::HttpRequest,
) -> impl Responder {
    let mut card_database = data.card_database.clone();
    let deck_lists = data.deck_lists.clone();

    // Map frontend deck names to deck file names

    // HashMap here is hashbrown with the project's FastHasher, which has no
    // `new()`; collect through the Default hasher instead.
    let deck_name_mapping: HashMap<&str, &str> = [
        ("Aqours Cup", "aqours_cup"),
        ("Muse Cup", "muse_cup"),
        ("Nijigaku Cup", "nijigaku_cup"),
        ("Liella Cup", "liella_cup"),
        ("Hasunosora Cup", "hasunosora_cup"),
        ("Fade Deck", "fade deck"),
    ]
    .into_iter()
    .collect();

    // Select deck based on request, default to first deck if not specified or not found

    let selected_deck_name = req.as_ref().and_then(|r| r.deck.as_deref());

    let deck_index = if let Some(name) = selected_deck_name {
        if let Some(file_name) = deck_name_mapping.get(name) {
            deck_lists.iter().position(|d| d.name == *file_name)
        } else {
            None
        }
    } else {
        None
    };

    // Check for custom decks: first try room's custom_decks, then global fallback
    let init_room_id_custom = get_room_id_from_req(&http_req);
    let (card_numbers1, card_numbers2, energy_nos1, energy_nos2) = {
        // Try room's custom decks first
        let room_decks = init_room_id_custom.as_ref().and_then(|rid| {
            let rooms = lock_recover(&data.rooms);
            rooms.get(rid).and_then(|r| r.custom_decks.clone())
        });
        if let Some(decks) = room_decks {
            let p0 = decks.get(&0).map(|d| d.main.clone()).unwrap_or_default();
            let p1 = decks.get(&1).map(|d| d.main.clone()).unwrap_or_default();
            let e0 = decks.get(&0).map(|d| d.energy.clone()).unwrap_or_default();
            let e1 = decks.get(&1).map(|d| d.energy.clone()).unwrap_or_default();
            (p0, p1, e0, e1)
        } else {
            let mut custom = lock_recover(&data.custom_decks);
            let mut custom_energy = lock_recover(&data.custom_energy_decks);
            if custom.contains_key(&0) || custom.contains_key(&1) {
                let p0 = custom.remove(&0).unwrap_or_default();
                let p1 = custom.remove(&1).unwrap_or_else(|| p0.clone());
                let e0 = custom_energy.remove(&0).unwrap_or_default();
                let e1 = custom_energy.remove(&1).unwrap_or_else(|| e0.clone());
                (p0, p1, e0, e1)
            } else if deck_lists.is_empty() {
                return HttpResponse::InternalServerError()
                    .json("No decks available. Ensure deck files are present in web_ui/decks/.");
            } else {
                let deck = if let Some(idx) = deck_index {
                    if idx >= deck_lists.len() {
                        &deck_lists[0]
                    } else {
                        &deck_lists[idx]
                    }
                } else {
                    &deck_lists[0]
                };
                let nos = deck_parser::DeckParser::deck_list_to_card_numbers(deck);
                (nos.clone(), nos, Vec::new(), Vec::new())
            }
        }
    };

    // C6: fresh entropy per match (see the room-init site above).
    crate::rng::seed(crate::rng::entropy_seed());
    let mut player1_deck = match deck_builder::DeckBuilder::build_deck_from_database(
        &mut card_database,
        card_numbers1,
    ) {
        Ok(mut deck) => {
            deck.shuffle_main_deck();

            deck.shuffle_energy_deck();

            deck
        }

        Err(e) => {
            log::debug!("Failed to build deck for Player 1: {}", e);

            return HttpResponse::InternalServerError().json("Failed to build deck for Player 1");
        }
    };

    let mut player2_deck = match deck_builder::DeckBuilder::build_deck_from_database(
        &mut card_database,
        card_numbers2,
    ) {
        Ok(mut deck) => {
            deck.shuffle_main_deck();

            deck.shuffle_energy_deck();

            deck
        }

        Err(e) => {
            log::debug!("Failed to build deck for Player 2: {}", e);

            return HttpResponse::InternalServerError().json("Failed to build deck for Player 2");
        }
    };

    // Merge separately-provided energy cards into decks
    {
        let deck_refs = [
            (&mut player1_deck, &energy_nos1),
            (&mut player2_deck, &energy_nos2),
        ];
        for (deck, energy_ids) in deck_refs {
            for eid in energy_ids {
                if let Some(template_id) = card_database.get_card_id(eid) {
                    let card_id = Arc::make_mut(&mut card_database).create_copy(template_id);
                    deck.energy_deck.push_back(card_id);
                }
            }
        }
    }

    let _ = deck_builder::DeckBuilder::add_default_energy_cards_from_database(
        &mut player1_deck,
        &mut card_database,
    );
    let _ = deck_builder::DeckBuilder::add_default_energy_cards_from_database(
        &mut player2_deck,
        &mut card_database,
    );

    // Create fresh players

    let mut player1 = Player::new("p1".to_string(), "Player 1".to_string(), true);

    let mut player2 = Player::new("p2".to_string(), "Player 2".to_string(), false);

    player1.set_main_deck(player1_deck.main_deck);

    player1.set_energy_deck(player1_deck.energy_deck);

    player2.set_main_deck(player2_deck.main_deck);

    player2.set_energy_deck(player2_deck.energy_deck);

    // Create fresh game state with CardDatabase

    let mut game_state = GameState::new(player1, player2, card_database);

    // Setup game (Rule 6.2)

    crate::game_setup::setup_game(&mut game_state);

    // Don't call settle_single_player_state here - game should start in RockPaperScissors phase

    log::debug!(
        "init_game complete, phase: {:?}",
        game_state.current_phase
    );

    let init_room_id = get_room_id_from_req(&http_req);
    if let Some(ref rid) = init_room_id {
        // Room context: write to room's state, history, frames
        let mut rooms = lock_recover(&data.rooms);
        if let Some(room) = rooms.get_mut(rid) {
            room.actions_dirty = true;
            room.history.clear();
            room.future.clear();
            room.frame_counter = 0;
            room.frame_history.clear();
            let gs = Arc::new(RwLock::new(game_state));
            let _dummy_action = FrameAction {
                action_type: "GameStart".to_string(),
                player_id: 0,
                card_id: None,
                card_indices: None,
                stage_area: None,
                use_baton_touch: false,
            };
            room.frame_history.push(FrameSnapshot::capture(
                &gs.read().unwrap(),
                0,
                "Game start".into(),
                FrameAction {
                    action_type: "GameStart".to_string(),
                    player_id: 0,
                    card_id: None,
                    card_indices: None,
                    stage_area: None,
                    use_baton_touch: false,
                },
            ));
            // For a VS AI room, the human seat is the session that called
            // init; the AI seat is the other one. Resolved once here, before
            // the rooms lock is dropped, so the opening reply loop knows who
            // to skip and the response can report `ai_turn` without
            // re-locking.
            let human_pid = get_session_token_from_req(&http_req)
                .and_then(|tok| room.sessions.get(&tok))
                .map(|s| s.player_id);
            let is_ai_room = room.is_ai_room;
            let ai_policy = room.ai_policy_kind();
            let ai_seat = human_pid.map(|h| 1 - h);
            room.game_state = Some(gs.clone());
            drop(rooms);
            notify_room_clients(&data, rid);

            // A freshly dealt game starts in RockPaperScissors, which is an
            // AI-seat decision. Without this the game NEVER STARTS in PvE:
            // the human has no legal action to submit, so `run_ai_replies` —
            // which only runs after a human action — is never reached, and
            // both sides wait forever. Play the AI's opening chain here, with
            // the same selected policy the rest of the match will use.
            if is_ai_room {
                if let Some(human) = human_pid {
                    let mut guard = gs.write().unwrap();
                    let moves = run_ai_replies(&data, Some(rid), &mut guard, human, ai_policy);
                    if moves > 0 {
                        log::debug!("[AI_REPLY] {} opening {} moves", moves, ai_policy.name());
                    }
                }
            }
            notify_room_clients(&data, rid);

            let display = crate::display::game_state_to_display(&gs.read().unwrap());
            let actions = actions_with_index(&gs.read().unwrap());
            let ai_turn = is_ai_room
                && ai_seat.is_some_and(|seat| {
                    !gs.read().unwrap().can_player_act(human_pid.unwrap_or(seat))
                        && gs.read().unwrap().can_player_act(seat)
                });
            let ui_config = lock_recover(&data.ui_config).clone();
            return HttpResponse::Ok().json(GameStateResponse {
                game_state: display,
                legal_actions: Some(actions),
                ui_config: Some(ui_config),
                ai_turn: Some(ai_turn),
            });
        }
    }

    // No room context: use global state
    let mut state_guard = lock_state!(data.game_state, write);
    *state_guard = game_state;
    invalidate_actions(&data, None);
    lock_recover(&data.history).clear();
    lock_recover(&data.future).clear();
    *lock_recover(&data.frame_counter) = 0;
    lock_recover(&data.frame_history).clear();
    lock_recover(&data.review_log).clear();
    let frame0 = FrameSnapshot::capture(
        &state_guard,
        0,
        "Game start".into(),
        FrameAction {
            action_type: "GameStart".to_string(),
            player_id: 0,
            card_id: None,
            card_indices: None,
            stage_area: None,
            use_baton_touch: false,
        },
    );
    lock_recover(&data.frame_history).push(frame0);

    let display = crate::display::game_state_to_display(&state_guard);
    let actions = actions_with_index(&state_guard);
    drop(state_guard);

    let ui_config = lock_recover(&data.ui_config).clone();
    HttpResponse::Ok().json(GameStateResponse {
        game_state: display,
        legal_actions: Some(actions),
        ui_config: Some(ui_config),
        ai_turn: None,
    })
}

fn build_cached_card_registry(card_database: &CardDatabase) -> serde_json::Value {
    let mut cards_with_abilities = Vec::new();
    for (card_id, card) in card_database.iter_cards() {
        let card_data = serde_json::json!({
            "id": card_id,
            "name": card.name,
            "card_no": card.card_no,
            "card_type": format!("{:?}", card.card_type),
            "blade": card.blade,
            "abilities": card.abilities.iter().map(|ar| {
                // Borrow via the cache peek — this builds the whole-card
                // registry once at startup.
                let ability_owned;
                let ability = crate::resolve_ability!(ar, ability_owned);
                serde_json::json!({
                    "text": ability.full_text,
                    "trigger": format!("{:?}", ability.triggers),
                    "triggers": ability.triggers,
                    "use_limit": ability.use_limit,
                    "is_null": ability.is_null
                })
            }).collect::<Vec<_>>()
        });
        cards_with_abilities.push(card_data);
    }
    serde_json::json!({
        "success": true,
        "count": card_database.cards.len(),
        "cards": cards_with_abilities
    })
}

/// Fetch the public ngrok URL using the ngrok API via raw TCP.
fn fetch_ngrok_url() -> Option<String> {
    use std::io::{Read, Write};
    let addr = "127.0.0.1:40439";
    let request = "GET /api/tunnels HTTP/1.1\r\nHost: localhost:40439\r\nConnection: close\r\n\r\n";
    if let Ok(mut stream) = std::net::TcpStream::connect(addr) {
        let _ = stream.write_all(request.as_bytes());
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        if let Some(body_start) = response.find("\r\n\r\n") {
            let body = &response[body_start + 4..];
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
                if let Some(tunnels) = json.get("tunnels").and_then(|t| t.as_array()) {
                    for tunnel in tunnels {
                        if let Some(uri) = tunnel.get("public_url").and_then(|u| u.as_str()) {
                            return Some(uri.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Launch cloudflared synchronously. Blocks until the tunnel URL is obtained,
/// then detaches the cloudflared process. This ensures the URL is printed before
/// the HTTP server starts, so it's visible in the console.
fn launch_cloudflared_sync(port: u16) {
    let port_str = format!("{}", port);
    // Resolve cloudflared.exe relative to the engine directory (CWD at startup)
    let cwd = std::env::current_dir().unwrap_or_default();
    let cwd_bin = cwd.join("cloudflared.exe");
    let cloudflared = if cwd_bin.exists() {
        std::fs::canonicalize(&cwd_bin).unwrap_or(cwd_bin)
    } else if let Ok(path) = std::env::var("PATH") {
        let paths: Vec<std::path::PathBuf> = std::env::split_paths(&path).collect();
        paths
            .iter()
            .map(|p| p.join("cloudflared.exe"))
            .find(|p| p.exists())
            .or_else(|| {
                paths
                    .iter()
                    .map(|p| p.join("cloudflared"))
                    .find(|p| p.exists())
            })
            .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
            .unwrap_or_else(|| {
                println!("cloudflared not found in PATH or engine/ directory.");
                println!(
                    "Install from: https://developers.cloudflare.com/cloudflared/quick-start/"
                );
                std::path::PathBuf::from("cloudflared_NOT_FOUND")
            })
    } else {
        println!("cloudflared: no PATH variable found.");
        std::path::PathBuf::from("cloudflared_NOT_FOUND")
    };
    if cloudflared.to_string_lossy().contains("NOT_FOUND") {
        return;
    }

    println!("Launching cloudflared tunnel...");
    let url = format!("http://localhost:{}", port_str);
    let mut child = match std::process::Command::new(&cloudflared)
        .args(["tunnel", "--url", &url])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            println!("Failed to launch cloudflared: {}", e);
            return;
        }
    };

    // Read stderr synchronously (cloudflared outputs URL to stderr)
    use std::io::BufRead;
    let stderr = child.stderr.take().unwrap();
    for line in std::io::BufReader::new(stderr).lines() {
        if let Ok(l) = line {
            if l.contains("trycloudflare.com") {
                if let Some(start) = l.find("https://") {
                    let tunnel_url: String = l[start..]
                        .chars()
                        .take_while(|c| !c.is_whitespace() && *c != '|')
                        .collect();
                    println!("========================================");
                    println!("  Internet access: {}", tunnel_url);
                    println!("  Share this URL with your opponent!");
                    println!("========================================");
                    // Detach — cloudflared keeps running in background
                    let _ = child;
                    return;
                }
            }
        }
    }
    println!("cloudflared tunnel URL not found. Check cloudflared output above.");
    let _ = child.kill();
}

/// Launch ngrok as a subprocess that tunnels the given port.
async fn launch_ngrok(port: u16, auth_token: Option<String>) {
    let port_str = format!("{}", port);
    let mut cmd = std::process::Command::new("ngrok");
    cmd.args(["http", &port_str, "--host-header", "rewrite"]);
    if let Some(ref token) = auth_token {
        cmd.env("NGROK_AUTHTOKEN", token);
    }
    match cmd.spawn() {
        Ok(child) => {
            // Give ngrok a moment to start
            tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
            let ngrok_url = fetch_ngrok_url();
            if let Some(url) = ngrok_url {
                println!("Internet access (ngrok): {}", url);
            } else {
                println!("ngrok started; check dashboard at https://dashboard.ngrok.com");
            }
            // Detach — don't wait for ngrok to exit
            let _ = child;
        }
        Err(e) => {
            println!(
                "Failed to launch ngrok: {}. Install from https://ngrok.com/download",
                e
            );
        }
    }
}
fn serialize_p1_state(gs: &GameState) -> Vec<u8> {
    let mut buf = Vec::new();
    let hand = &gs.player1.hand.cards;
    buf.push(hand.len().u8_count());
    for &c in hand.iter() {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    for &c in &gs.player1.stage.stage {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    for &c in &gs.player2.stage.stage {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    buf
}
fn action_type_to_idx(at: Option<&str>) -> u8 {
    match at.and_then(|s| s.parse::<crate::game_setup::ActionType>().ok()) {
        Some(t) => crate::bot::encoding::action_type_index(&t)
            .unwrap_or(crate::bot::encoding::ACTION_TYPE_UNENCODED),
        None => 0,
    }
}

/// Returns true for loopback / RFC 1918 LAN origins used during local dev
/// (`start.bat`, LAN testing from a phone, etc.). Browsers attach `Origin`
/// to `<script type="module">` and fetch() calls even when same-origin, and
/// actix-cors rejects unlisted origins with 400 — so without this the local
/// UI can't load its own JS. Public internet origins are still restricted to
/// the explicit allow-list above; LAN is only accepted over plain http.
fn is_local_dev_origin(origin: &actix_web::http::header::HeaderValue) -> bool {
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let (is_https, rest) = match origin
        .strip_prefix("http://")
        .map(|r| (false, r))
        .or_else(|| origin.strip_prefix("https://").map(|r| (true, r)))
    {
        Some(v) => v,
        None => return false,
    };
    let host = rest.split(':').next().unwrap_or("").trim_matches(['[', ']']);
    if host == "localhost" || host == "127.0.0.1" || host == "::1" {
        return true;
    }
    if is_https {
        return false;
    }
    let octets: Vec<&str> = host.split('.').collect();
    if octets.len() != 4 {
        return false;
    }
    match (octets[0].parse::<u8>(), octets[1].parse::<u8>()) {
        (Ok(10), _) => true,
        (Ok(192), Ok(168)) => true,
        (Ok(172), Ok(b)) if (16..=31).contains(&b) => true,
        _ => false,
    }
}

pub async fn run_web_server() -> std::io::Result<()> {
    run_web_server_with_ngrok(None).await
}

pub async fn run_web_server_with_ngrok(ngrok_authtoken: Option<String>) -> std::io::Result<()> {
    // Enable structured verdict items in the in-game rule log when RABUKA_RULE_LOG=1
    if std::env::var("RABUKA_RULE_LOG").as_deref() == Ok("1") {
        crate::ability::debug::set_debug(true);
    }

    let rooms = Arc::new(Mutex::new(HashMap::default()));

    // Initialize card database (only loaded once at startup)
    let cards_path = PathBuf::from("../cards/cards.json");
    let card_database = match card_loader::CardLoader::load_cards_from_file(&cards_path) {
        Ok(cards) => Arc::new(CardDatabase::load_or_create(cards)),
        Err(e) => {
            log::debug!("Failed to load cards: {}", e);
            Arc::new(CardDatabase::new())
        }
    };

    // Load deck lists once at startup and cache them
    let deck_lists = Arc::new(deck_parser::DeckParser::parse_all_decks().unwrap_or_default());

    // Build card registry JSON once at startup
    let card_registry = Arc::new(build_cached_card_registry(&card_database));

    // Create default players
    let player1 = Player::new("p1".to_string(), "Player 1".to_string(), true);
    let player2 = Player::new("p2".to_string(), "Player 2".to_string(), false);

    let game_state = Arc::new(RwLock::new(GameState::new(
        player1.clone(),
        player2.clone(),
        card_database.clone(),
    )));

    let app_state = web::Data::new(AppState {
        game_state: game_state.clone(),
        rooms: rooms.clone(),
        ui_config: Arc::new(Mutex::new(UiConfig::default())),
        card_database: card_database.clone(),
        deck_lists: deck_lists.clone(),
        card_registry: card_registry.clone(),
        history: Arc::new(Mutex::new(Vec::new())),
        future: Arc::new(Mutex::new(Vec::new())),
        custom_decks: Arc::new(Mutex::new(HashMap::default())),
        custom_energy_decks: Arc::new(Mutex::new(HashMap::default())),
        frame_counter: Arc::new(Mutex::new(0)),
        frame_history: Arc::new(Mutex::new(Vec::new())),
        review_log: Arc::new(Mutex::new(Vec::new())),
        cached_actions: Arc::new(Mutex::new(Vec::new())),
        actions_dirty: Arc::new(Mutex::new(true)),
        room_broadcasts: Arc::new(Mutex::new(HashMap::default())),
        // Start WebSocket relay actor
        relay_addr: SyncArbiter::start(1, || WsRelayActor {
            sessions: HashMap::new(),
        }),
    });

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let bind_addr = format!("0.0.0.0:{}", port);
    let local_ip = local_ip_address::local_ip().unwrap_or_else(|_| "127.0.0.1".parse().unwrap());
    println!("Game UI: http://127.0.0.1:{}", port);
    println!("LAN access: http://{}:{}", local_ip, port);

    if let Some(token) = ngrok_authtoken {
        let ngrok_future = launch_ngrok(port, Some(token));
        tokio::spawn(ngrok_future);
    }
    // Try to launch cloudflared tunnel for internet access (silent if not found)
    launch_cloudflared_sync(port);

    // Periodic room cleanup: every 60s, remove rooms with no sessions or stale rooms
    {
        let rooms = rooms.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let mut rooms_lock = lock_recover(&rooms);
                let before = rooms_lock.len();
                rooms_lock.retain(|id, room| {
                    let empty = room.sessions.is_empty();
                    let stale = now.saturating_sub(room.last_active) > 1200; // 20 min
                    let keep = !empty && !stale;
                    if !keep {
                        let reason = if empty { "no sessions" } else { "idle 20m" };
                        log::info!("[CLEANUP] Removing stale room {} ({})", id, reason);
                    }
                    keep
                });
                let removed = before - rooms_lock.len();
                if removed > 0 {
                    log::info!(
                        "[CLEANUP] Removed {} stale room(s), {} remaining",
                        removed,
                        rooms_lock.len()
                    );
                }
            }
        });
    }

    // Recording helpers
    // Need to also add recording fields to room construction

    HttpServer::new(move || {
        let cors = Cors::default()
            .allowed_origin("https://trioskosmos.github.io")
            // Local dev: browsers send `Origin` on <script type="module">
            // and other CORS-mode fetches even when same-origin, so the
            // local server must allow itself (loopback + LAN). Without this
            // every module script fails with 400 Bad Request.
            .allowed_origin_fn(|origin, _req_head| is_local_dev_origin(origin))
            .allowed_methods(vec!["GET", "POST", "OPTIONS", "HEAD"])
            .allowed_headers(vec![
                actix_web::http::header::CONTENT_TYPE,
                actix_web::http::header::AUTHORIZATION,
                actix_web::http::header::HeaderName::from_static("x-session-token"),
                actix_web::http::header::HeaderName::from_static("x-room-id"),
                actix_web::http::header::ACCEPT,
                actix_web::http::header::ORIGIN,
            ])
            .expose_headers(vec![
                actix_web::http::header::HeaderName::from_static("access-control-allow-origin"),
            ])
            .supports_credentials()
            .max_age(3600);

        App::new()
            .wrap(cors)
            .app_data(app_state.clone())
            .route("/health", web::get().to(health_check))
            .route("/metrics", web::get().to(get_metrics))
            .route("/api/game-state", web::get().to(get_game_state))
            .route("/api/game-state/delta", web::get().to(game_state_delta))
            .route(
                "/api/game-state/version",
                web::get().to(get_game_state_version),
            )
            .route("/api/events", web::get().to(sse_events))
            .route("/api/actions", web::get().to(get_actions))
            .route("/api/actions/legal", web::get().to(get_legal_actions))
            .route("/api/execute-action", web::post().to(execute_action))
            .route("/api/init", web::post().to(init_game))
            .route("/api/status", web::get().to(get_status))
            .route("/api/set_ai", web::post().to(set_ai))
            .route("/api/ui/config", web::post().to(set_ui_config))
            .route("/api/undo", web::post().to(undo))
            .route("/api/redo", web::post().to(redo))
            .route("/api/exec", web::post().to(exec_code))
            .route("/api/debug/rewind", web::post().to(debug_rewind))
            .route("/api/debug/redo", web::post().to(debug_redo))
    .route("/api/debug/snapshot", web::get().to(debug_snapshot))
    .route("/api/debug/dump_state", web::get().to(debug_snapshot))
            .route("/api/debug/frames", web::get().to(debug_frames))
            .route("/api/debug/dump_frames", web::get().to(debug_dump_frames))
            .route("/api/debug/conditions", web::get().to(debug_conditions))
            .route("/api/bot/eval", web::get().to(bot_eval))
            .route("/api/bot/review", web::get().to(bot_review))
            .route("/api/bot/review/clear", web::post().to(bot_review_clear))
            .route("/api/export_game", web::get().to(export_game))
            .route("/api/import_game", web::post().to(import_game))
            .route("/api/get_decks", web::get().to(get_decks))
            .route("/api/get_random_deck", web::get().to(get_random_deck))
            .route("/api/get_test_deck", web::get().to(get_test_deck))
            .route("/api/get_card_registry", web::get().to(get_card_registry))
            .route("/api/set_deck", web::post().to(set_deck))
            .route("/api/rooms/list", web::get().to(rooms_list))
            .route("/api/rooms/spectate", web::get().to(rooms_spectate))
            .route("/api/rooms/create", web::post().to(rooms_create))
            .route("/api/rooms/join", web::post().to(rooms_join))
            .route("/api/rooms/leave", web::post().to(rooms_leave))
            // WebSocket relay for WASM P2P
            .route("/api/relay", web::get().to(ws_relay))
            // Static files with explicit CORS
            // NOTE: /wasm must be mounted BEFORE / — the wasm-bindgen JS glue,
            // the Web Worker, and test.html all request /wasm/*. The bundle
            // lives at web_ui/public/wasm/ (checked in), which under the
            // catch-all "/" mount would resolve to /public/wasm/* (404).
            .service(
                fs::Files::new("/wasm", "../web_ui/public/wasm")
                    .prefer_utf8(true)
                    .use_last_modified(true),
            )
            .service(
                fs::Files::new("/engine", "../engine")
                    .prefer_utf8(true)
                    .use_last_modified(true)
            )
            .service(
                fs::Files::new("/cards", "../cards")
                    .prefer_utf8(true)
                    .use_last_modified(true)
            )
            .service(
                fs::Files::new("/", "../web_ui")
                    .index_file("index.html")
                    .prefer_utf8(true)
                    .use_last_modified(true),
            )
    })
    .bind(&bind_addr)
    .map_err(|e| {
        log::debug!("Failed to bind to address: {}", e);
        std::io::Error::new(std::io::ErrorKind::AddrInUse, e)
    })?
    .run()
    .await
}

