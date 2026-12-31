//! lltcgweb bridge: play Rabuka bots under the loveliveradio.ca PHP referee.
//!
//! The PHP server (`api.php`) is authoritative in a bridge match: it owns the
//! real game state, resolves every ability, and rejects illegal actions. This
//! module translates the *filtered* PHP state a regular client receives into
//! a Rust [`GameState`], asks a registry bot ([`BotKind`], v18 by default) for
//! a decision in Rust action space, and translates that decision back into
//! the PHP `{type, data}` action vocabulary.
//!
//! Fairness contract (the whole point of the exercise):
//! - The opponent's `deck_snapshot`, hand, deck contents and face-down live
//!   zone are **never read** from the state. Their API sends `deck_snapshot`
//!   to clients (an upstream leak the bridge deliberately does not exploit);
//!   hidden zones are filled with determinized placeholders sampled only from
//!   a decklist the *harness* declares (mirror protocol) or, failing that,
//!   from our own deck composition.
//! - Our own main/energy deck order is reshuffled before translation: the
//!   PHP API sends the exact order to the owning client, and a fair bot must
//!   not peek at future draws.
//! - Prompts are answered from the PHP prompt payload alone (no Rust model
//!   is consulted), with a generic candidate scorer and payload-variant
//!   retry driven by harness feedback. Unmapped prompt types are reported
//!   in `meta.prompt_type` instead of guessed silently.
//!
//! The bridge never executes anything in Rust against the real game; local
//! loop-execution on the reconstructed state is used only to let the bot's
//! own mulligan/live-set choosers run to completion (the same single-step
//! routing `bot_arena` uses), after which the accumulated selections are
//! translated into the PHP one-shot payloads.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::bot::registry::BotKind;
use crate::card::{Card, CardDatabase};
use crate::game_setup::{generate_possible_actions, ActionType};
use crate::game_state::{GameState, Phase};
use crate::player::Player;
use crate::types::TurnPhase;

// ---------------------------------------------------------------------------
// Small deterministic RNG (xorshift64*)  Eno dependency, reproducible picks.
// ---------------------------------------------------------------------------

struct XorShift(u64);

impl XorShift {
    fn new(seed: u64) -> Self {
        XorShift(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        (self.next_u64() % n as u64) as usize
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

// ---------------------------------------------------------------------------
// Request / cache
// ---------------------------------------------------------------------------

/// One bridge decision request (one NDJSON line on the bin's stdin).
#[derive(Clone, Debug)]
pub struct BridgeRequest {
    pub room_id: String,
    pub seat: String,
    pub bot: String,
    pub seed: u64,
    pub state: Value,
    pub our_main: Vec<String>,
    pub our_energy: Vec<String>,
    pub opp_main: Option<Vec<String>>,
    pub opp_energy: Option<Vec<String>>,
    /// Diagnostic-only: keep the seat's deck order exact instead of
    /// shuffling it (replay diffing). Live play always shuffles.
    pub open_deck_order: bool,
    /// `{"failed_type": "...", "failed_card_id": "...", "failed_slot": "...",
    /// "failed_ability_index": N}` from a rejected post, or the prompt
    /// payload keys that already failed (`failed_data_keys`: [..]).
    pub feedback: Option<Value>,
}

impl BridgeRequest {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let get_str = |k: &str, default: &str| -> String {
            v.get(k)
                .and_then(Value::as_str)
                .unwrap_or(default)
                .to_string()
        };
        let get_list = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let opt_list = |k: &str| -> Option<Vec<String>> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
        };
        Ok(BridgeRequest {
            room_id: get_str("room_id", "noroom"),
            seat: get_str("seat", "p2"),
            bot: get_str("bot", "v18"),
            seed: v.get("seed").and_then(Value::as_u64).unwrap_or(0),
            state: v
                .get("state")
                .cloned()
                .ok_or_else(|| "request.state required".to_string())?,
            our_main: get_list("our_main"),
            our_energy: get_list("our_energy"),
            opp_main: opt_list("opp_main"),
            opp_energy: opt_list("opp_energy"),
            open_deck_order: v
                .get("open_deck_order")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            feedback: v.get("feedback").cloned(),
        })
    }

    fn seat_idx(&self) -> u8 {
        if self.seat == "p2" {
            1
        } else {
            0
        }
    }

    fn opp_id(&self) -> &'static str {
        if self.seat == "p2" {
            "p1"
        } else {
            "p2"
        }
    }
}

struct RoomDb {
    db: CardDatabase,
    instances: HashMap<String, i16>,
    /// Cached anonymous placeholder copies for hidden zones, built once from
    /// the harness-declared deck pool. Copy ids are i16 (`create_copy`
    /// increments unchecked), so minting fresh placeholders per decision
    /// would exhaust the id space inside one game; a rotating window over
    /// a fixed pool keeps ids bounded and still varies across requests.
    placeholders_main: Vec<i16>,
    placeholders_energy: Vec<i16>,
    ph_cursor: usize,
    /// Cached DB snapshot Arc, valid while `instances.len()` is
    /// unchanged since it was taken. Avoids deep-cloning the whole
    /// card database on every decision (and every sim re-translate).
    snapshot: Option<(usize, Arc<CardDatabase>)>,
}

/// Long-lived bridge state: immutable card templates plus one mutable
/// `CardDatabase` per room (copy ids are per-room, capped by i16 range).
pub struct RoomCache {
    templates: Arc<Vec<Card>>,
    rooms: HashMap<String, RoomDb>,
}

impl RoomCache {
    pub fn new(cards_path: &std::path::Path) -> Result<Self, String> {
        let cards = crate::card_loader::CardLoader::load_cards_from_file(cards_path)
            .map_err(|e| format!("load {}: {e}", cards_path.display()))?;
        Ok(RoomCache::with_templates(Arc::new(cards)))
    }

    /// Wrap already-loaded card templates (shared ownership: loading
    /// cards.json per cache is the dominant cost when many caches are
    /// built, e.g. one per test — callers that build many caches should
    /// load once and share the Arc).
    pub fn with_templates(templates: Arc<Vec<Card>>) -> Self {
        RoomCache {
            templates,
            rooms: HashMap::new(),
        }
    }

    pub fn reset_room(&mut self, room_id: &str) {
        self.rooms.remove(room_id);
    }

    fn room(&mut self, room_id: &str) -> &mut RoomDb {
        self.rooms.entry(room_id.to_string()).or_insert_with(|| RoomDb {
            db: CardDatabase::load_or_create((*self.templates).clone()),
            instances: HashMap::new(),
            placeholders_main: Vec::new(),
            placeholders_energy: Vec::new(),
            ph_cursor: 0,
            snapshot: None,
        })
    }
}

// ---------------------------------------------------------------------------
// PHP helpers
// ---------------------------------------------------------------------------

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], |a| a.as_slice())
}

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn i64_of(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

/// Multiset-subtract `used` card_nos from `pool`.
fn pool_minus(pool: &[String], used: &[String]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for u in used {
        *counts.entry(u.as_str()).or_default() += 1;
    }
    let mut out: Vec<String> = Vec::new();
    for p in pool {
        match counts.get_mut(p.as_str()) {
            Some(c) if *c > 0 => *c -= 1,
            _ => out.push(p.clone()),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Translation: PHP filtered state -> Rust GameState
// ---------------------------------------------------------------------------

struct Translated {
    gs: GameState,
    /// Rust copy id -> PHP instance_id (for mapping main-phase actions back).
    id_to_instance: HashMap<i16, String>,
    /// Our hand instance_ids in zone order (for mulligan/live translation).
    our_hand_instances: Vec<String>,
}

fn register_instance(
    room: &mut RoomDb,
    id_to_instance: &mut HashMap<i16, String>,
    inst: &str,
    card_no: &str,
) -> Result<i16, String> {
    if let Some(&id) = room.instances.get(inst) {
        id_to_instance.insert(id, inst.to_string());
        return Ok(id);
    }
    let Some(tpl) = room.db.get_card_id(card_no) else {
        return Err(format!("unknown card_no {card_no} (instance {inst})"));
    };
    if room.instances.len() > 20_000 {
        return Err("card copy id space exhausted for room".into());
    }
    let id = room.db.create_copy(tpl);
    room.instances.insert(inst.to_string(), id);
    id_to_instance.insert(id, inst.to_string());
    Ok(id)
}

fn register_list(
    list: &[Value],
    room: &mut RoomDb,
    id_to_instance: &mut HashMap<i16, String>,
    instance_to_id: &mut HashMap<String, i16>,
) -> Result<Vec<i16>, String> {
    let mut out: Vec<i16> = Vec::new();
    for c in list {
        let (Some(inst), Some(no)) = (s(c, "instance_id"), s(c, "card_no")) else {
            continue;
        };
        if no == "?" || no.is_empty() {
            continue;
        }
        let id = register_instance(room, id_to_instance, inst, no)?;
        instance_to_id.insert(inst.to_string(), id);
        out.push(id);
    }
    Ok(out)
}

fn sample_placeholders(
    n: usize,
    pool: &[String],
    is_energy: bool,
    room: &mut RoomDb,
    rng: &mut XorShift,
) -> Vec<i16> {
    let cached_len = if is_energy {
        room.placeholders_energy.len()
    } else {
        room.placeholders_main.len()
    };
    if cached_len == 0 {
        let mut idxs: Vec<usize> = (0..pool.len()).collect();
        rng.shuffle(&mut idxs);
        let mut built: Vec<i16> = Vec::new();
        for &pi in idxs.iter().take(300) {
            let Some(tpl) = room.db.get_card_id(&pool[pi]) else {
                continue;
            };
            built.push(room.db.create_copy(tpl));
        }
        if is_energy {
            room.placeholders_energy = built;
        } else {
            room.placeholders_main = built;
        }
    }
    let pool_ids: &[i16] = if is_energy {
        &room.placeholders_energy
    } else {
        &room.placeholders_main
    };
    if pool_ids.is_empty() || n == 0 {
        return Vec::new();
    }
    let start = room.ph_cursor % pool_ids.len();
    room.ph_cursor = room.ph_cursor.wrapping_add(n.max(1));
    (0..n)
        .map(|k| pool_ids[(start + k) % pool_ids.len()])
        .collect()
}

fn translate(cache: &mut RoomCache, req: &BridgeRequest) -> Result<Translated, String> {
    let state = &req.state;
    let players_v = state
        .get("players")
        .ok_or_else(|| "state.players missing".to_string())?;
    let seat = req.seat_idx();
    let first = s(state, "first_player").unwrap_or("p1").to_string();
    let turn = i64_of(state, "turn").clamp(1, 255) as u8;
    let seq = i64_of(state, "seq").max(0) as u64;
    let mut rng = XorShift::new(
        req.seed ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seat as u64).wrapping_mul(0x2545),
    );

    let room = cache.room(&req.room_id);
    let mut id_to_instance: HashMap<i16, String> = HashMap::new();
    let mut instance_to_id: HashMap<String, i16> = HashMap::new();
    let mut our_hand_instances: Vec<String> = Vec::new();

    // Register every real instance first (both seats, fixed zone order).
    // NOTE: `players[pid].deck_snapshot` is deliberately never touched.

    let mut built: [Option<Player>; 2] = [None, None];
    let mut opp_visible_nos: Vec<String> = Vec::new();

    for (idx, pid) in ["p1", "p2"].iter().enumerate() {
        let Some(pv) = players_v.get(*pid) else {
            continue;
        };
        let is_us = idx as u8 == seat;
        let first_attacker = first == *pid;
        let mut player = Player::new(
            pid.to_string(),
            s(pv, "name").unwrap_or(pid).to_string(),
            first_attacker,
        );

        // Hand (opponent hand is [] in PvP views; real in solo-CPU views).
        let hand_list = arr(pv, "hand");
        let hand_ids = register_list(hand_list, room, &mut id_to_instance, &mut instance_to_id)?;
        if is_us {
            our_hand_instances = hand_list
                .iter()
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
        }
        player.hand.add_cards(hand_ids.iter().copied());
        let hand_count_declared = pv.get("hand_count").and_then(Value::as_u64).unwrap_or(hand_list.len() as u64) as usize;

        // Stage + stacked members.
        let stage_v = pv.get("stage").cloned().unwrap_or(Value::Null);
        for (slot_i, slot_name) in ["left", "center", "right"].iter().enumerate() {
            let Some(cell) = stage_v.get(*slot_name) else {
                continue;
            };
            if cell.is_null() {
                continue;
            }
            let Some(inst) = s(cell, "instance_id") else {
                continue;
            };
            let Some(no) = s(cell, "card_no") else {
                continue;
            };
            let id = register_instance(room, &mut id_to_instance, inst, no)?;
            instance_to_id.insert(inst.to_string(), id);
            player.stage.set_slot(slot_i, id);
            for under in arr(cell, "stacked_members") {
                let (Some(uinst), Some(uno)) = (s(under, "instance_id"), s(under, "card_no")) else {
                    continue;
                };
                let uid = register_instance(room, &mut id_to_instance, uinst, uno)?;
                instance_to_id.insert(uinst.to_string(), uid);
                player.stage.push_under(slot_i, uid);
            }
            if (i64_of(cell, "entered_turn") == turn as i64 && turn >= 1)
                || cell.get("entered_this_turn").and_then(Value::as_bool).unwrap_or(false)
            {
                player.deployed_this_turn.push(id);
            }
            if !is_us {
                opp_visible_nos.push(no.to_string());
            }
        }

        // Energy zone: active prefix convention.
        let ez = arr(pv, "energy_zone");
        let mut ez_ids: Vec<i16> = Vec::new();
        let mut waited: Vec<i16> = Vec::new();
        for c in ez {
            let (Some(inst), Some(no)) = (s(c, "instance_id"), s(c, "card_no")) else {
                continue;
            };
            let id = register_instance(room, &mut id_to_instance, inst, no)?;
            instance_to_id.insert(inst.to_string(), id);
            if c.get("active").and_then(Value::as_bool).unwrap_or(true) {
                ez_ids.push(id);
            } else {
                waited.push(id);
            }
        }
        let active_count = ez_ids.len() as u8;
        ez_ids.extend(waited);
        player.energy_zone.add_cards_wait(ez_ids);
        player.energy_zone.set_active_count(active_count);

        // Waiting room / success lives (public zones).
        for zone_key in ["waiting_room", "success_lives"] {
            let list = arr(pv, zone_key);
            let ids = register_list(list, room, &mut id_to_instance, &mut instance_to_id)?;
            if zone_key == "waiting_room" {
                player.waitroom.add_cards(ids);
                if !is_us {
                    for c in list {
                        if let Some(no) = s(c, "card_no") {
                            opp_visible_nos.push(no.to_string());
                        }
                    }
                }
            } else {
                player.success_live_card_zone.add_cards(ids);
            }
        }

        // Live zone: real cards for us; opponent stubs (card_no "?") skipped
        // here and filled with placeholders below.
        let live_list = arr(pv, "live_zone");
        let mut live_hidden = 0usize;
        for c in live_list {
            let (Some(inst), Some(no)) = (s(c, "instance_id"), s(c, "card_no")) else {
                continue;
            };
            if no == "?" {
                live_hidden += 1;
                continue;
            }
            let id = register_instance(room, &mut id_to_instance, inst, no)?;
            instance_to_id.insert(inst.to_string(), id);
            player.live_card_zone.add_card(id);
            if c.get("revealed").and_then(Value::as_bool).unwrap_or(false) && !is_us {
                opp_visible_nos.push(no.to_string());
            }
        }
        let face_up = live_hidden == 0 && !player.live_card_zone.cards.is_empty();
        player.live_card_zone.set_face_up(face_up);

        // Decks. Our own lists are real instances but order must not leak
        // into decisions: shuffle below. Opponent lists are [] (counts only).
        let main_list = arr(pv, "main_deck");
        let mut main_ids = register_list(main_list, room, &mut id_to_instance, &mut instance_to_id)?;
        if is_us && !req.open_deck_order {
            rng.shuffle(&mut main_ids);
        }
        player.main_deck.add_cards(main_ids);
        let energy_list = arr(pv, "energy_deck");
        let mut energy_ids = register_list(energy_list, room, &mut id_to_instance, &mut instance_to_id)?;
        if is_us && !req.open_deck_order {
            rng.shuffle(&mut energy_ids);
        }
        player.energy_deck.add_cards(energy_ids);

        // Opponent hidden-zone placeholders (determinized sample).
        if !is_us {
            let opp_main_pool: Vec<String> = match &req.opp_main {
                Some(m) => pool_minus(m, &opp_visible_nos),
                None => pool_minus(&req.our_main, &opp_visible_nos),
            };
            let opp_energy_pool: Vec<String> = req
                .opp_energy
                .clone()
                .unwrap_or_else(|| req.our_energy.clone());
            let need_hand = hand_count_declared.saturating_sub(player.hand.cards.len());
            if need_hand > 0 {
                let ph = sample_placeholders(need_hand, &opp_main_pool, false, room, &mut rng);
                player.hand.add_cards(ph);
            }
            let need_live = live_hidden;
            if need_live > 0 {
                let ph = sample_placeholders(need_live, &opp_main_pool, false, room, &mut rng);
                player.live_card_zone.add_cards(ph);
            }
            let main_count = pv
                .get("main_deck_count")
                .and_then(Value::as_u64)
                .unwrap_or(player.main_deck.cards.len() as u64) as usize;
            let need_main = main_count.saturating_sub(player.main_deck.cards.len());
            if need_main > 0 {
                let ph = sample_placeholders(need_main, &opp_main_pool, false, room, &mut rng);
                player.main_deck.add_cards(ph);
            }
            let energy_count = pv
                .get("energy_deck_count")
                .and_then(Value::as_u64)
                .unwrap_or(player.energy_deck.cards.len() as u64) as usize;
            let need_energy = energy_count.saturating_sub(player.energy_deck.cards.len());
            if need_energy > 0 {
                let ph = sample_placeholders(need_energy, &opp_energy_pool, true, room, &mut rng);
                player.energy_deck.add_cards(ph);
            }
        }

        built[idx] = Some(player);
    }

    let room = cache.room(&req.room_id);
    let db_arc: Arc<CardDatabase> = {
        // Snapshot the room DB (with all copies) for this decision.
        // Reuse the cached snapshot while no new instances were
        // registered since it was taken (placeholder copies are built
        // before the first snapshot and reused after); cloning keeps
        // copy-id allocation monotonic in the cached room DB, and any
        // writer goes through Arc::make_mut on its own clone.
        match &room.snapshot {
            Some((n, arc)) if *n == room.instances.len() => Arc::clone(arc),
            _ => {
                let arc = Arc::new(room.db.clone());
                room.snapshot = Some((room.instances.len(), Arc::clone(&arc)));
                arc
            }
        }
    };
    let p1 = built[0].take().ok_or_else(|| "p1 missing".to_string())?;
    let p2 = built[1].take().ok_or_else(|| "p2 missing".to_string())?;
    let mut gs = GameState::new(p1, p2, db_arc);
    reconcile_instance_map(&mut instance_to_id, room);

    gs.turn_number = turn;
    let php_phase = s(state, "phase").unwrap_or("").to_string();
    let active_pid = s(state, "active_player").unwrap_or("").to_string();
    let seat_pid = req.seat.clone();
    let (phase, turn_phase) = map_phase(&php_phase, &first, &active_pid, &seat_pid);
    gs.current_phase = phase;
    gs.current_turn_phase = turn_phase;

    // Member orientation + once-per-turn ability use, from PHP card dicts.
    let players_v = state.get("players").cloned().unwrap_or(Value::Null);
    for (idx, pid) in ["p1", "p2"].iter().enumerate() {
        let Some(pv) = players_v.get(*pid) else { continue };
        let stage_v = pv.get("stage").cloned().unwrap_or(Value::Null);
        for slot_name in ["left", "center", "right"] {
            let Some(cell) = stage_v.get(slot_name) else { continue };
            if cell.is_null() {
                continue;
            }
            let Some(inst) = s(cell, "instance_id") else { continue };
            let Some(&id) = instance_to_id.get(inst) else { continue };
            // PHP waitMember sets in_wait+active=false together; an
            // explicit active=false alone also means rested.
            let in_wait = cell.get("in_wait").and_then(Value::as_bool).unwrap_or(false)
                || cell.get("active").and_then(Value::as_bool) == Some(false);
            if in_wait {
                gs.set_orientation(id, "wait");
            }
            if let Some(used) = cell.get("abilities_used").and_then(Value::as_object) {
                for key in used.keys() {
                    // "<instance_id>:<idx>", incl. inherit variants
                    // "<host>:inherit:<stacked>:<srcIdx>"  Ethe trailing
                    // numeric component is the ability index either way.
                    if let Some((_, tail)) = key.rsplit_once(':') {
                        if let Ok(ab_idx) = tail.parse::<usize>() {
                            *gs.turn_limited_abilities_used
                                .entry((id, ab_idx, idx as u8))
                                .or_default() += 1;
                        }
                    }
                }
            }
            // Per-turn auto-use counters (`_auto_uses_<idx>` on the member
            // dict, bp7/bp8/hs_pb1 handlers): mirror into both Rust
            // counters so generate_possible_actions doesn't re-offer
            // exhausted abilities the referee will reject.
            if let Some(obj) = cell.as_object() {
                for (k, v) in obj {
                    let Some(suffix) = k.strip_prefix("_auto_uses_") else {
                        continue;
                    };
                    let Ok(ab_idx) = suffix.parse::<usize>() else {
                        continue;
                    };
                    let count = v.as_i64().unwrap_or(0).clamp(0, 255) as u8;
                    if count == 0 {
                        continue;
                    }
                    *gs.turn_limited_abilities_used
                        .entry((id, ab_idx, idx as u8))
                        .or_default() += count;
                    match gs
                        .auto_ability_trigger_counts
                        .iter_mut()
                        .find(|(cid, _)| *cid == crate::card::CardId::from_raw(id))
                    {
                        Some((_, c)) => *c = c.saturating_add(count),
                        None => gs
                            .auto_ability_trigger_counts
                            .push((crate::card::CardId::from_raw(id), count)),
                    }
                }
            }
            // Timed blade bonus granted by an earlier effect this Live.
            let blade_bonus = cell
                .get("live_blade_bonus")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if blade_bonus != 0 {
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Blade,
                    id,
                    crate::core::game_modifiers::Modifier::Add(
                        blade_bonus.clamp(-32000, 32000) as i16,
                    ),
                );
            }
            // Timed score bonus on the stage member itself
            // (grantMemberLiveScoreBonus in PHP).
            let score_bonus = cell
                .get("live_score_bonus")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if score_bonus != 0 {
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Score,
                    id,
                    crate::core::game_modifiers::Modifier::Add(
                        score_bonus.clamp(-32000, 32000) as i16,
                    ),
                );
            }
            // Granted bonus hearts on the member dict (color names or
            // {color,count} entries; pink=01 red=02 yellow=03 green=04
            // blue=05 purple=06 orange=08 per both DBs' printed hearts).
            if let Some(bh) = cell.get("bonus_hearts").and_then(Value::as_array) {
                for e in bh {
                    let (color_name, cnt): (String, i64) = match e {
                        Value::String(s) => (s.clone(), 1),
                        Value::Object(_) => (
                            s(e, "color").unwrap_or("").to_string(),
                            e.get("count").and_then(Value::as_i64).unwrap_or(1),
                        ),
                        _ => continue,
                    };
                    if cnt == 0 {
                        continue;
                    }
                    let hc = match color_name.to_lowercase().as_str() {
                        "pink" => Some(crate::card::HeartColor::Heart01),
                        "red" => Some(crate::card::HeartColor::Heart02),
                        "yellow" => Some(crate::card::HeartColor::Heart03),
                        "green" => Some(crate::card::HeartColor::Heart04),
                        "blue" => Some(crate::card::HeartColor::Heart05),
                        "purple" => Some(crate::card::HeartColor::Heart06),
                        "orange" => Some(crate::card::parse_heart_color("heart08")),
                        other if other.starts_with("heart") || other.starts_with("b_heart") => {
                            Some(crate::card::parse_heart_color(other))
                        }
                        _ => None,
                    };
                    if let Some(hc) = hc {
                        gs.mods
                            .add_heart_modifier(id, hc, cnt.clamp(-32000, 32000) as i16);
                    } else {
                        log::debug!("[llcg] unmapped bonus heart color {color_name:?}");
                    }
                }
            }
        }
        // Timed score bonuses on revealed live-zone cards.
        for card in arr(pv, "live_zone") {
            let Some(inst) = s(card, "instance_id") else { continue };
            let Some(&id) = instance_to_id.get(inst) else { continue };
            let bonus = card
                .get("live_score_bonus")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if bonus != 0 {
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Score,
                    id,
                    crate::core::game_modifiers::Modifier::Add(
                        bonus.clamp(-32000, 32000) as i16,
                    ),
                );
            }
        }
    }

    gs.recalculate_constants();
    Ok(Translated {
        gs,
        id_to_instance,
        our_hand_instances,
    })
}

fn reconcile_instance_map(instance_to_id: &mut HashMap<String, i16>, room: &RoomDb) {
    // Placeholders created during this request got fresh copy ids that are
    // not in `instance_to_id`; they carry no PHP instance and need no entry.
    // Real instances registered earlier in the room may be missing from the
    // local map if this request's state omitted a zone  Ebackfill from room.
    for (inst, id) in &room.instances {
        instance_to_id.entry(inst.clone()).or_insert(*id);
    }
}

fn map_phase(php: &str, first: &str, active: &str, seat: &str) -> (Phase, TurnPhase) {
    let active_is_first = active == first;
    match php {
        "coin_flip" => (Phase::RockPaperScissors, TurnPhase::FirstAttackerNormal),
        "setup" => {
            if seat == first {
                (Phase::MulliganFirstAttacker, TurnPhase::FirstAttackerNormal)
            } else {
                (Phase::MulliganSecondAttacker, TurnPhase::FirstAttackerNormal)
            }
        }
        "active_first" | "main_first" => (Phase::Main, TurnPhase::FirstAttackerNormal),
        "active_second" | "main_second" => (Phase::Main, TurnPhase::SecondAttackerNormal),
        "live_set" => {
            if seat == first {
                (
                    Phase::LiveCardSetFirstAttacker,
                    TurnPhase::Live,
                )
            } else {
                (
                    Phase::LiveCardSetSecondAttacker,
                    TurnPhase::Live,
                )
            }
        }
        "live_start_effects" | "live_performance_first" | "live_judge" => {
            let _ = active_is_first;
            (Phase::FirstAttackerPerformance, TurnPhase::Live)
        }
        "live_performance_second" | "live_success_effects" => {
            (Phase::SecondAttackerPerformance, TurnPhase::Live)
        }
        _ => (Phase::Main, TurnPhase::FirstAttackerNormal),
    }
}

// ---------------------------------------------------------------------------
// Bot dispatch (mirrors match_runner::ai_pick_action_bot routing)
// ---------------------------------------------------------------------------

fn bot_pick(
    gs: &GameState,
    actions: &[crate::game_setup::Action],
    me: u8,
    kind: BotKind,
    route: Route,
) -> crate::game_setup::Action {
    let checkpoint = crate::rng::checkpoint();
    let action = match route {
        Route::Mulligan => kind.choose_mulligan(gs, actions, &gs.card_database),
        Route::LiveSet => kind.choose_live_set(gs, actions, &gs.card_database),
        Route::Action => kind.choose_action(gs, actions, me),
    };
    crate::rng::restore(checkpoint);
    action
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Mulligan,
    LiveSet,
    Action,
}

/// Run the bot's own mulligan/live-set chooser to completion on the local
/// reconstructed state; return the accumulated hand-index selections.
fn loop_select(
    gs: &mut GameState,
    me: u8,
    kind: BotKind,
    route: Route,
) -> Vec<usize> {
    for _ in 0..20 {
        if gs.has_pending_choice() {
            break;
        }
        let actions = generate_possible_actions(gs);
        if actions.is_empty() {
            break;
        }
        let action = bot_pick(gs, &actions, me, kind, route);
        if matches!(
            action.action_type,
            ActionType::ConfirmMulligan
                | ActionType::SkipMulligan
                | ActionType::ConfirmLiveCardSet
                | ActionType::SkipLiveCardSet
                | ActionType::FinishLiveCardSet
        ) {
            break;
        }
        if crate::game_setup::execute_action(gs, &action).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(gs);
    }
    let picked: Vec<u8> = match route {
        Route::Mulligan => gs.mulligan_selected_indices.iter().copied().collect(),
        _ => gs.live_card_selected_indices.iter().copied().collect(),
    };
    picked.into_iter().map(|i| i as usize).collect()
}

// ---------------------------------------------------------------------------
// PHP prompt adapter (no Rust model  Egeneric candidate scoring)
// ---------------------------------------------------------------------------

fn card_score(c: &Value) -> i64 {
    let hearts: i64 = c
        .get("hearts")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                .sum()
        })
        .unwrap_or(0);
    let blade = i64_of(c, "blade");
    let blade_hearts = c
        .get("blade_hearts")
        .and_then(Value::as_array)
        .map_or(0, |a| a.len() as i64);
    let score = i64_of(c, "score") + i64_of(c, "loveca_point");
    let cost = i64_of(c, "cost");
    score * 3 + blade * 2 + blade_hearts * 2 + hearts * 2 - cost
}

fn collect_candidates(prompt: &Value) -> Vec<Value> {
    // Union of every card-list field, deduped by instance. Several prompt
    // types carry parallel lists (own stage vs opponent stage, revealed
    // vs hand); the resolver validates membership in its expected zone,
    // and the feedback rotation (excluding the rejected instance) walks
    // the union until it finds an eligible card.
    let mut out: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for key in [
        "candidates", "options", "cards", "targets", "members", "choices_cards", "revealed",
        "looked", "looked_cards", "deck_top", "top_cards", "pool", "stage_members",
    ] {
        if let Some(a) = prompt.get(key).and_then(Value::as_array) {
            for c in a {
                if let Some(inst) = s(c, "instance_id") {
                    if seen.insert(inst.to_string()) {
                        out.push(c.clone());
                    }
                }
            }
        }
    }
    out
}

fn prompt_pick_count(prompt: &Value, default: usize) -> usize {
    for key in [
        "exact_pick", "max_pick", "pick_max", "pick_min", "max_wait", "max_members",
        "bottom_count", "discard_count", "pick_count", "count", "need", "discard",
    ] {
        if let Some(n) = prompt.get(key).and_then(Value::as_u64) {
            return (n as usize).max(1);
        }
        if let Some(ab) = prompt.get("ability") {
            if let Some(n) = ab.get(key).and_then(Value::as_u64) {
                return (n as usize).max(1);
            }
        }
    }
    default
}

fn prompt_failed_keys(req: &BridgeRequest) -> Vec<String> {
    req.feedback
        .as_ref()
        .and_then(|f| f.get("failed_data_keys"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Tier-4 prompt-time discard simulation: fabricate one `ChoiceSelect`
/// action per hand card, score them with the v8 static evaluator on
/// the reconstructed state (no execution, no queue mutation), remove
/// the winner, repeat. Returns PHP discard_ids in pick order.
fn simulate_discard_pick(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    need: usize,
    exclude: Option<&str>,
) -> Option<Vec<String>> {
    let tr = translate(cache, req).ok()?;
    let me = req.seat_idx();
    let mut sim = tr.gs.clone();
    // NOTE: no fabricated pending choice — scoring below evaluates
    // resulting states directly (manual hand mutation + Pass leaf),
    // because executing fabricated ChoiceSelect actions through the
    // resume path needs a real paused ability entry (only activations
    // have one; standalone prompts do not).
    #[allow(unreachable_code)]
    {
        let hand_ids: Vec<i16> = sim.seat_player(me).hand.cards.iter().copied().collect();
        let stage_ids: Vec<i16> = sim.seat_player(me).stage.stage.iter().copied().filter(|c| *c >= 0).collect();
        let anchor = hand_ids.first().copied().or_else(|| stage_ids.first().copied());
        if let Some(rid) = anchor {
            if let Some(card) = sim.card_database.get_card(rid) {
                if let Some(aref) = card.abilities.first() {
                    sim.ability_queue.enqueue(crate::ability::queue::AbilityQueueEntry {
                        card_no: card.card_no.clone().into(),
                        player_id: sim.seat_player(me).id.clone(),
                        ability: aref.resolve(),
                        ability_index: 0,
                        card_id: Some(rid),
                        trigger_type: crate::types::AbilityTrigger::Activation,
                        completed: false,
                        cost_paid: true,
                        cost_waived: false,
                        cost_paid_index: 0,
                        choice_card_no: None,
                        conditional_choice: None,
                        effect_started: false,
                        use_limit_recorded: true,
                        optional_cost_result: Some(true),
                        optional_moves_all_moved: None,
                        choice_player_id: None,
                        trigger_snapshots: crate::ability::queue::TriggerSnapshots::default(),
                        pending_actions: Vec::new(),
                        resolver: None,
                        triggering_member_id: None,
                        choice_effect_text: None,
                        choice_repeats_remaining: 0,
                        condition_cache: smallvec::SmallVec::new(),
                    });
                }
            }
        }
    }
    // (No fabricated pending choice: scoring below mutates clones
    // directly and leaf-scores the results via a Pass action.)
    let mut picked: Vec<String> = Vec::new();
    for _ in 0..need {
        let hand_now: Vec<i16> = sim.seat_player(me).hand.cards.iter().copied().collect();
        if hand_now.is_empty() {
            break;
        }
        // Score each candidate by the leaf value of the resulting
        // state (manual mutation + Pass-action leaf score — the
        // scorer's Pass branch is the pure leaf, no execution).
        let pass_act = dummy_action(ActionType::Pass, "pass");
        // Dict scores for cheapest-on-tie: Pass leaf ties are common
        // (measured identical leaves discard the first hand card —
        // often the strongest — under strict-> comparison).
        let dict_scores: std::collections::HashMap<String, i64> = {
            let seat_pid = req.seat.as_str();
            let mut m = std::collections::HashMap::new();
            if let Some(hand) = req
                .state
                .get("players")
                .and_then(|p| p.get(seat_pid))
                .and_then(|pl| pl.get("hand"))
                .and_then(Value::as_array)
            {
                for c in hand {
                    if let Some(inst) = s(c, "instance_id") {
                        m.insert(inst.to_string(), card_score(c));
                    }
                }
            }
            m
        };
        let mut best_rid: Option<i16> = None;
        let mut best_score = f64::NEG_INFINITY;
        let mut best_dict = i64::MAX;
        for rid in &hand_now {
            let Some(inst) = tr.id_to_instance.get(rid) else {
                continue;
            };
            if Some(inst.as_str()) == exclude || picked.contains(inst) {
                continue;
            }
            let mut cand = sim.clone();
            if let Some(pos) = cand.seat_player(me).hand.cards.iter().position(|c| c == rid) {
                cand.seat_player_mut(me).hand.remove_at(pos);
                cand.seat_player_mut(me).waitroom.add_card(*rid);
            }
            let s = crate::bot::strategy_v8::score_actions_v8(&cand, std::slice::from_ref(&pass_act), me);
            let v = s.first().map(|(v, _)| *v).unwrap_or(f64::NEG_INFINITY);
            log::debug!("[llcg-discard-sim] cand {inst} leaf={v}");
            let d = dict_scores.get(inst.as_str()).copied().unwrap_or(i64::MAX);
            if v > best_score + 1e-9 || ((v - best_score).abs() <= 1e-9 && d < best_dict) {
                best_score = v;
                best_dict = d;
                best_rid = Some(*rid);
            }
        }
        let Some(rid) = best_rid else { break };
        let inst = tr.id_to_instance.get(&rid)?.clone();
        picked.push(inst);
        if let Some(pos) = sim.seat_player(me).hand.cards.iter().position(|c| *c == rid) {
            sim.seat_player_mut(me).hand.remove_at(pos);
        }
    }
    if picked.len() == need {
        Some(picked)
    } else {
        None
    }
}

/// Tier-4 prompt-time pick simulation: leaf-score each candidate by
/// manually mutating a clone (WR/looked→hand, live→success) and
/// scoring the resulting state via the v8 Pass-leaf. Returns the
/// winning PHP instance_id.
fn simulate_pick_choice(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    prompt: &Value,
    candidates: &[Value],
) -> Option<String> {
    let tr = translate(cache, req).ok()?;
    let me = req.seat_idx();
    let ptype = s(prompt, "type").unwrap_or("");
    let pass_act = dummy_action(ActionType::Pass, "pass");
    let rev: HashMap<&str, i16> = tr
        .id_to_instance
        .iter()
        .map(|(k, v)| (v.as_str(), *k))
        .collect();
    macro_rules! take_from {
        ($cards:expr, $rid:expr) => {{
            match $cards.iter().position(|c| *c == $rid) {
                Some(pos) => {
                    $cards.remove(pos);
                    true
                }
                None => false,
            }
        }};
    }
    let mut best: Option<(f64, String)> = None;
    for cand in candidates {
        let inst = s(cand, "instance_id")?;
        let rid = *rev.get(inst)?;
        let mut sim = tr.gs.clone();
        let found = {
            let p = sim.seat_player_mut(me);
            if ptype == "pick_judge_success_live" {
                let f = take_from!(p.live_card_zone.cards, rid);
                if f {
                    p.success_live_card_zone.add_card(rid);
                }
                f
            } else if ptype == "optional_wait_group_member_blade" {
                // Waiting the candidate: leaf value drops by exactly the
                // contributions that member stops providing.
                p.stage.stage.contains(&rid)
            } else {
                // WR / looked-at / hand picks land in hand.
                let f = take_from!(p.waitroom.cards, rid)
                    || take_from!(p.live_card_zone.cards, rid);
                if f {
                    p.hand.add_card(rid);
                }
                f
            }
        };
        if !found {
            continue;
        }
        if ptype == "optional_wait_group_member_blade" {
            sim.set_orientation(rid, "wait");
        }
        if ptype == "pick_wr_leave_stage_add" {
            // Faithful mutation: the source Member leaves Stage to WR
            // (constant across candidates; the Energy side effect is
            // handled by the dedicated branch in answer_prompt).
            if let Some(src_inst) = s(prompt, "source_id") {
                if let Some(&srid) = rev.get(src_inst) {
                    let p = sim.seat_player_mut(me);
                    // Stage is a fixed [i16; 3]; empty slot sentinel -1.
                    if let Some(pos) = p.stage.stage.iter().position(|c| *c == srid) {
                        p.stage.set_slot(pos, -1);
                        p.waitroom.add_card(srid);
                    }
                }
            }
        }
        let scores =
            crate::bot::strategy_v8::score_actions_v8(&sim, std::slice::from_ref(&pass_act), me);
        let v = scores.first().map(|(v, _)| *v).unwrap_or(f64::NEG_INFINITY);
        if best.as_ref().map_or(true, |(bv, _)| v > *bv) {
            best = Some((v, inst.to_string()));
        }
    }
    best.map(|(_, inst)| inst)
}

/// Answer a PHP `pending_prompt` owned by our seat. Returns PHP action data
/// for `resolve_prompt`, or an error naming the unmapped type.
fn answer_prompt(
    req: &BridgeRequest,
    state: &Value,
    prompt: &Value,
    mut cache: Option<&mut RoomCache>,
) -> Result<Value, String> {
    let ptype = s(prompt, "type").unwrap_or("").to_string();
    let failed = prompt_failed_keys(req);
    let seat_pid = req.seat.clone();
    let seat_player = state
        .get("players")
        .and_then(|p| p.get(seat_pid.as_str()))
        .cloned()
        .unwrap_or(Value::Null);

    let choices: Vec<String> = prompt
        .get("choices")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    // Multi-step prompts are step-aware in PHP (`confirm` -> yes/no,
    // `pick_hand` -> card_id, `deck_pos` -> top/bottom; see their own
    // cpu-loop dispatch). A pick/discard step must be answered with a
    // card selection even when the prompt still carries yes/no choices
    // from its confirm step  Esending {choice:"yes"} there is the
    // classic permanent loop ("Invalid hand card").
    let step = s(prompt, "step").unwrap_or("").to_string();
    let pick_step = step.starts_with("pick") || step == "discard";
    let is_discard = ptype.contains("discard")
        || prompt.get("need_discard").is_some()
        || step == "discard";
    let mut candidates = collect_candidates(prompt);
    if candidates.is_empty() && (is_discard || (pick_step && step.contains("hand"))) {
        if let Some(hand) = seat_player.get("hand").and_then(Value::as_array) {
            candidates = hand.clone();
        }
    }
    let failed_instance = req
        .feedback
        .as_ref()
        .and_then(|f| s(f, "failed_card_id"))
        .map(str::to_string);

    // Exact-shape prompts whose payload is not a scored pick. Mirrors the
    // PHP handlers / their own CPU dispatch (cpu-loop.js):
    // - order_sources: EVERY candidate exactly once, in a chosen order.
    // - surveil_arrange: partition looked cards into top_ids + wr_ids.
    // - pick_member_return_energy: {member_id, count}.
    // - opponent_text_answer: {answer_text}.
    if ptype.ends_with("order_sources") {
        // Genuine Tier-4 first: bot chooses the trigger order in the
        // clone (SelectAutoAbility); fallback is PHP's candidate order.
        let cand_values: Vec<Value> = arr(prompt, "candidates").to_vec();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(ids) = simulate_order_sources(cache, req, prompt, &cand_values) {
                log::debug!("[llcg-ordersim] genuine order picked {ids:?}");
                return Ok(json!({ "card_ids": ids }));
            }
            log::debug!("[llcg-ordersim] genuine order unavailable, prompt order fallback");
        }
        let ids: Vec<String> = cand_values
            .iter()
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "card_ids": ids }));
        }
    }
    if ptype == "surveil_arrange" {
        let mut pool: Vec<Value> = arr(prompt, "looked_cards").to_vec();
        if pool.is_empty() {
            pool = candidates.clone();
        }
        if pool.is_empty() {
            if let Some(stash) = state.get("surveil_stash").and_then(Value::as_array) {
                pool = stash.clone();
            }
        }
        let return_all = prompt
            .get("return_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut ranked: Vec<(i64, String)> = pool
            .iter()
            .filter_map(|c| {
                s(c, "instance_id").map(|id| (card_score(c), id.to_string()))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0));
        let all_ids: Vec<String> = ranked.iter().map(|(_, id)| id.clone()).collect();
        if return_all {
            return Ok(json!({ "choice": "confirm", "top_ids": all_ids, "wr_ids": [] }));
        }
        let keep = (all_ids.len() + 1) / 2;
        return Ok(json!({
            "choice": "confirm",
            "top_ids": all_ids[..keep],
            "wr_ids": all_ids[keep..],
        }));
    }
    if ptype == "pick_member_return_energy" {
        if let Some(m) = arr(prompt, "members").first() {
            if let Some(mid) = s(m, "instance_id") {
                let count = m.get("stacked_count").and_then(Value::as_u64).unwrap_or(1);
                return Ok(json!({ "member_id": mid, "count": count }));
            }
        }
    }
    // wait_swap_wr_member_center (3-step): discard_hand
    // {discard_ids x1} -> pick_stage_member {slot} (only members
    // whose cost+bonus has a WR match are viable) -> pick_wr_member
    // {card_id}. Generic leaves discard_hand unmapped.
    if ptype == "wait_swap_wr_member_center" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        if step == "discard_hand" {
            let hand: Vec<Value> = seat_player
                .get("hand")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut ranked: Vec<(i64, String)> = hand
                .iter()
                .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
                .collect();
            ranked.sort_by_key(|(sc, _)| *sc);
            if let Some((_, id)) = ranked.first() {
                return Ok(json!({ "discard_ids": [id.clone()] }));
            }
            return Ok(json!({ "choice": "skip" }));
        }
        if step == "pick_stage_member" {
            let bonus = ab.get("cost_bonus").and_then(Value::as_i64).unwrap_or(2);
            let group = s(&ab, "group").unwrap_or("");
            let wr_costs: Vec<i64> = seat_player
                .get("waiting_room")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|c| {
                            (s(c, "card_type_en") == Some("Member")
                                || s(c, "card_type") == Some("メンバー"))
                                && (group.is_empty()
                                    || s(c, "group") == Some(group)
                                    || s(c, "subunit") == Some(group))
                        })
                        .map(|c| i64_of(c, "cost"))
                        .collect()
                })
                .unwrap_or_default();
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "slot").is_some()
                        && s(c, "instance_id")
                            .map_or(false, |id| Some(id) != failed_instance.as_deref())
                        && wr_costs.contains(&(i64_of(c, "cost") + bonus))
                })
                .collect();
            cands.sort_by_key(|c| i64_of(c, "blade") + i64_of(c, "cost"));
            if let Some(c0) = cands.first() {
                if let Some(slot) = s(c0, "slot") {
                    return Ok(json!({ "slot": slot }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
        if step == "pick_wr_member" {
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
    }
    // spbp2_discard_liella_choice (3-step): pick_hand {card_id} must
    // match prompt.group (handler throws otherwise) -> choose
    // energy/hearts/both -> pick_member {slot}. Generic is_discard
    // path hijacks every step with discard_ids.
    if ptype == "spbp2_discard_liella_choice" {
        let group = s(prompt, "group").unwrap_or("Superstar").to_string();
        if step == "pick_hand" {
            let hand: Vec<Value> = seat_player
                .get("hand")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let in_group = |c: &Value| {
                s(c, "group") == Some(group.as_str())
                    || s(c, "subunit") == Some(group.as_str())
                    || c.get("subunits")
                        .and_then(Value::as_array)
                        .map_or(false, |a| a.iter().any(|v| v.as_str() == Some(group.as_str())))
            };
            let mut pool: Vec<&Value> = hand
                .iter()
                .filter(|c| {
                    in_group(c)
                        && s(c, "instance_id")
                            .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            if pool.is_empty() {
                pool = hand
                    .iter()
                    .filter(|c| {
                        s(c, "instance_id")
                            .map_or(false, |id| Some(id) != failed_instance.as_deref())
                    })
                    .collect();
            }
            pool.sort_by_key(|c| card_score(c));
            if let Some(c0) = pool.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
        if step == "choose" {
            let has_recipient = seat_player
                .get("stage")
                .and_then(Value::as_array)
                .is_none()
                && seat_player
                    .get("stage")
                    .and_then(Value::as_object)
                    .map_or(false, |stage| {
                        stage.values().any(|cell| {
                            !cell.is_null()
                                && (s(cell, "group") == Some(group.as_str())
                                    || s(cell, "subunit") == Some(group.as_str()))
                        })
                    });
            let pick = if choices.iter().any(|c| c == "both") {
                "both"
            } else if has_recipient && choices.iter().any(|c| c == "hearts") {
                "hearts"
            } else if choices.iter().any(|c| c == "energy") {
                "energy"
            } else {
                "energy"
            };
            return Ok(json!({ "choice": pick }));
        }
        if step == "pick_member" {
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
            if let Some(c0) = cands.first() {
                if let Some(slot) = s(c0, "slot") {
                    return Ok(json!({ "slot": slot }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
    }
    // ssd1_reveal_group_deck (3-step): confirm yes -> pick_hand
    // {card_id} of a group hand card -> deck_pos {choice:top|bottom}
    // (+blade). Reveal the WEAKEST candidate and bury it on the
    // bottom (generic strongest-pick + generic bottom buried our
    // best card; stale merged candidates diverted deck_pos to a
    // card pick with no choice at all).
    if ptype == "ssd1_reveal_group_deck" {
        if step == "deck_pos" {
            return Ok(json!({ "choice": "bottom" }));
        }
        if step == "pick_hand" {
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by_key(|c| card_score(c));
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
        // confirm step (and any unrecognized step): accept.
        return Ok(json!({ "choice": "yes" }));
    }
    // choose_heart_* (modifier / other_member / mus_member / per_success):
    // payload is {choice: color} validated against ability.heart_choices.
    // Pick the color with the largest deficit vs our set lives' needs
    // (specific-color deficit plus unfillable any-deficit), instead of
    // the generic first-choice pick.
    if ptype.starts_with("choose_heart") {
        let color_choices: Vec<String> = choices
            .iter()
            .filter(|c| {
                matches!(
                    c.to_lowercase().as_str(),
                    "pink" | "red" | "yellow" | "green" | "blue" | "purple" | "orange"
                )
            })
            .cloned()
            .collect();
        if !color_choices.is_empty() {
            let mut supply: std::collections::HashMap<String, i64> = Default::default();
            let add_hearts = |card: &Value, supply: &mut std::collections::HashMap<String, i64>| {
                if let Some(list) = card.get("hearts").and_then(Value::as_array) {
                    for h in list {
                        if let (Some(c), Some(n)) = (s(h, "color"), h.get("count").and_then(Value::as_i64)) {
                            *supply.entry(c.to_string()).or_default() += n;
                        }
                    }
                }
                if let Some(list) = card.get("bonus_hearts").and_then(Value::as_array) {
                    for h in list {
                        match h {
                            Value::String(c) => {
                                *supply.entry(c.clone()).or_default() += 1;
                            }
                            Value::Object(_) => {
                                if let Some(c) = s(h, "color") {
                                    let n = h.get("count").and_then(Value::as_i64).unwrap_or(1);
                                    *supply.entry(c.to_string()).or_default() += n;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            };
            if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
                for cell in stage.values() {
                    if !cell.is_null() {
                        add_hearts(cell, &mut supply);
                    }
                }
            }
            let mut needs: std::collections::HashMap<String, i64> = Default::default();
            let mut any_need: i64 = 0;
            for card in arr(&seat_player, "live_zone") {
                for key in ["required_hearts", "need_heart", "need_hearts", "hearts"] {
                    let Some(v) = card.get(key) else { continue };
                    match v {
                        Value::Array(list) => {
                            for h in list {
                                let Some(c) = s(h, "color") else { continue };
                                let n = h.get("count").and_then(Value::as_i64).unwrap_or(1);
                                let cl = c.to_lowercase();
                                if cl == "any" || cl == "wild" || cl == "gray" || cl == "all" {
                                    any_need += n;
                                } else {
                                    *needs.entry(cl).or_default() += n;
                                }
                            }
                            break;
                        }
                        Value::Object(map) => {
                            for (c, n) in map {
                                let cl = c.to_lowercase();
                                let cnt = n.as_i64().unwrap_or(1);
                                if cl == "any" || cl == "wild" || cl == "gray" || cl == "all" {
                                    any_need += cnt;
                                } else {
                                    *needs.entry(cl).or_default() += cnt;
                                }
                            }
                            break;
                        }
                        _ => {}
                    }
                }
            }
            let surplus: i64 = needs
                .keys()
                .chain(supply.keys())
                .collect::<std::collections::HashSet<_>>()
                .iter()
                .map(|c| {
                    (supply.get(*c).copied().unwrap_or(0)
                        - needs.get(*c).copied().unwrap_or(0))
                    .max(0)
                })
                .sum();
            let any_deficit = (any_need - surplus).max(0);
            let mut best: Option<(i64, String)> = None;
            for c in &color_choices {
                let cl = c.to_lowercase();
                let deficit = (needs.get(&cl).copied().unwrap_or(0)
                    - supply.get(&cl).copied().unwrap_or(0))
                    .max(0)
                    + any_deficit;
                if best.as_ref().map_or(true, |(b, _)| deficit > *b) {
                    best = Some((deficit, c.clone()));
                }
            }
            if let Some((_, pick)) = best {
                return Ok(json!({ "choice": pick }));
            }
        }
    }
    // effect_discard_hand with pick_mode=deck_top (ssd1_live_start_draw
    // follow-up): handler reads card_ids (NOT discard_ids) and reverses
    // them onto the deck top — so send cheapest first (priciest last =
    // on top, drawn next), exact count.
    if ptype == "effect_discard_hand"
        && s(prompt, "pick_mode") == Some("deck_top")
    {
        let need = prompt_pick_count(prompt, 1);
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter_map(|c| {
                s(c, "instance_id").map(|id| (card_score(c), id.to_string()))
            })
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        let ids: Vec<String> = ranked.iter().take(need).map(|(_, id)| id.clone()).collect();
        if ids.len() == need && !ids.is_empty() {
            return Ok(json!({ "card_ids": ids }));
        }
    }
    // ssd1_live_start_draw confirm: draw 1, put `deck_top` back on top.
    // Yes whenever the deck can be drawn from (handler draws free when
    // hand < put-back count); mirrors their CPU (yes except easy).
    if ptype == "ssd1_live_start_draw" {
        let deck_n = seat_player
            .get("main_deck_count")
            .and_then(Value::as_u64)
            .or_else(|| {
                seat_player
                    .get("main_deck")
                    .and_then(Value::as_array)
                    .map(|a| a.len() as u64)
            })
            .unwrap_or(0);
        return Ok(json!({ "choice": if deck_n > 0 { "yes" } else { "no" } }));
    }
    // on_enter_blade_self_and_pick_group: handler reads data.slot (choice
    // as slot string also accepted); card_id payloads silently skip.
    // Grant goes to one OTHER group member. Genuine Tier-4 first
    // (live-start scan in clone — prompt carries no source_id, scan
    // is player-wide; measured: pending blade choice emits, bot
    // ties to first action at Performance leaf); adapter fallback
    // strongest active candidate.
    if ptype == "on_enter_blade_self_and_pick_group" {
        let cands_all: Vec<Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .cloned()
            .collect();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_live_start_target(cache, req, prompt, &cands_all, false) {
                if let Some(cand) = cands_all.iter().find(|c| s(c, "instance_id") == Some(id.as_str())) {
                    if let Some(slot) = s(cand, "slot") {
                        log::debug!("[llcg-livesim] blade-self genuine sim picked {id} slot={slot}");
                        return Ok(json!({ "slot": slot }));
                    }
                }
            }
            log::debug!("[llcg-livesim] blade-self genuine sim unavailable, adapter fallback");
        }
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").is_some())
            .collect();
        cands.sort_by(|a, b| {
            let aw = a.get("in_wait").and_then(Value::as_bool).unwrap_or(false);
            let bw = b.get("in_wait").and_then(Value::as_bool).unwrap_or(false);
            aw.cmp(&bw)
                .then(i64_of(b, "blade").cmp(&i64_of(a, "blade")))
        });
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // auto_on_ally_wait_activate_blade: confirm -> pick_waited
    // ({member_id, slot}, strongest waited candidate, mirroring their
    // CPU) -> discard ({discard_ids} exact count, cheapest first).
    if ptype == "auto_on_ally_wait_activate_blade" {
        if step == "pick_waited" {
            let mut cands: Vec<&Value> = arr(prompt, "waited_candidates")
                .iter()
                .chain(arr(prompt, "candidates").iter())
                .collect();
            cands.sort_by(|a, b| i64_of(b, "blade").cmp(&i64_of(a, "blade")));
            if let Some(c0) = cands.first() {
                let mut data = json!({});
                if let Some(mid) = s(c0, "instance_id") {
                    data["member_id"] = json!(mid);
                }
                if let Some(slot) = s(c0, "slot") {
                    data["slot"] = json!(slot);
                }
                if data.as_object().is_some_and(|o| !o.is_empty()) {
                    return Ok(data);
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
        if step == "discard" {
            // Cheapest-first (sim discard leaf ties to first hand card
            // here — measured discarding the strong card; cheapest is
            // the correct cost payment for a fixed +blade reward).
            let need = prompt
                .get("discard_count")
                .and_then(Value::as_u64)
                .unwrap_or(1) as usize;
            let hand: Vec<Value> = seat_player
                .get("hand")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut ranked: Vec<(i64, String)> = hand
                .iter()
                .filter_map(|c| {
                    s(c, "instance_id").map(|id| (card_score(c), id.to_string()))
                })
                .collect();
            ranked.sort_by_key(|(sc, _)| *sc);
            let ids: Vec<String> =
                ranked.iter().take(need).map(|(_, id)| id.clone()).collect();
            if ids.len() == need {
                return Ok(json!({ "discard_ids": ids }));
            }
            return Ok(json!({ "choice": "no" }));
        }
    }
    // optional_discard_prompt: single-step confirm+cost payload. Handler
    // pays energy then discards exact need (ability.discard, or up to
    // max_discard) with optional filter/group restrictions on the
    // discarded cards — generic cheapest injection can violate the
    // filter and loop on rejection. Filter-aware pick here.
    if ptype == "optional_discard_prompt" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let free_cost = ab.get("free_cost").and_then(Value::as_bool).unwrap_or(false)
            || prompt.get("free_cost").and_then(Value::as_bool).unwrap_or(false);
        let energy_cost = if free_cost {
            0
        } else {
            ab.get("energy_cost").and_then(Value::as_i64).unwrap_or(0)
        };
        let ez_active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        let filter = s(&ab, "filter").unwrap_or("").to_string();
        let discard_group = s(&ab, "discard_group")
            .map(str::to_string)
            .or_else(|| {
                if s(&ab, "type") == Some("optional_discard_prompt") {
                    s(&ab, "group").map(str::to_string)
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter(|c| {
                let type_ok = match filter.as_str() {
                    "live" => s(c, "card_type_en") == Some("Live")
                        || s(c, "card_type") == Some("ライブ"),
                    "member" => s(c, "card_type_en") == Some("Member")
                        || s(c, "card_type") == Some("メンバー"),
                    _ => true,
                };
                let group_ok = discard_group.is_empty()
                    || s(c, "group") == Some(discard_group.as_str())
                    || s(c, "subunit") == Some(discard_group.as_str());
                type_ok && group_ok
            })
            .filter_map(|c| {
                s(c, "instance_id").map(|id| (card_score(c), id.to_string()))
            })
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        let max_discard = if free_cost {
            0
        } else {
            ab.get("max_discard").and_then(Value::as_u64).unwrap_or(0) as usize
        };
        let exact_need = if free_cost {
            0
        } else {
            ab.get("discard").and_then(Value::as_u64).unwrap_or(1) as usize
        };
        let want = if max_discard > 0 {
            max_discard.min(ranked.len())
        } else {
            exact_need
        };
        let min_needed = if max_discard > 0 { 1 } else { exact_need };
        let yes = ez_active >= energy_cost
            && ranked.len() >= min_needed
            && (max_discard > 0 || ranked.len() >= exact_need);
        let mut data = json!({ "choice": if yes { "yes" } else { "no" } });
        if yes {
            if energy_cost > 0 {
                data["pay"] = json!(true);
            }
            if want > 0 {
                let ids: Vec<String> =
                    ranked.iter().take(want).map(|(_, id)| id.clone()).collect();
                data["discard_ids"] = json!(ids);
            }
        }
        return Ok(data);
    }
    // both_wr_member_to_empty_stage pick_wr step: handler validates
    // card_id ∈ candidates, Member, cost <= max_cost. Play the strongest
    // affordable WR member (enters in Wait on an empty slot next step).
    if ptype == "both_wr_member_to_empty_stage" && step == "pick_wr" {
        let max_cost = prompt
            .get("max_cost")
            .and_then(Value::as_i64)
            .or_else(|| {
                prompt
                    .get("ability")
                    .and_then(|a| a.get("max_cost"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(2);
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| i64_of(c, "cost") <= max_cost)
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // auto_yell_no_live_retry: yes/no retry of the yell. Retrying can
    // only replace the current yell reveal — accept (their CPU has no
    // dedicated dispatch; generic yes matches observed play).
    if ptype == "auto_yell_no_live_retry" {
        return Ok(json!({ "choice": "yes" }));
    }
    // activate_energy_up_to: payload is {choice: "<n>"} with 0<=n<=max
    // (handler intval()s the choice string). Activate as many waited
    // Energy as allowed (their CPU: min(max, inactive)).
    if ptype == "activate_energy_up_to" {
        let max = prompt.get("max").and_then(Value::as_i64).unwrap_or(6);
        let inactive = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| !c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        let n = max.max(0).min(inactive).max(0);
        return Ok(json!({ "choice": n.to_string() }));
    }
    // blade_per_discarded_pick_member: despite the name this is a MEMBER
    // pick (handler reads card_id/choice; discard_ids silently grants
    // nothing). The generic is_discard path would misfire on the name.
    // Genuine Tier-4 first (live-start scan in clone: bot answers
    // the discard choice, then scores the native blade-target
    // choice — emission fixed engine-side in target.rs for
    // non-member sources, PL!HS-sd1-020-SD). Bypass fallback below
    // (active-first + blade-heart need match) when sim unavailable.
    if ptype == "blade_per_discarded_pick_member" {
        let cands_all: Vec<Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .cloned()
            .collect();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_live_start_target(cache, req, prompt, &cands_all, false) {
                log::debug!("[llcg-livesim] blade genuine sim picked {id}");
                return Ok(json!({ "card_id": id }));
            }
            log::debug!("[llcg-livesim] blade genuine sim unavailable, adapter fallback");
        }
        // Fallback scoring (bypass for the emission gap): ACTIVE
        // members first (granted blade expires at live end; a waited
        // member contributes nothing this live), then blade_hearts
        // matching set-live needs, then dict strength.
        let mut needs: std::collections::HashMap<String, i64> = Default::default();
        for card in arr(&seat_player, "live_zone") {
            for key in ["required_hearts", "need_heart", "need_hearts", "hearts"] {
                let Some(v) = card.get(key) else { continue };
                if let Some(list) = v.as_array() {
                    for h in list {
                        if let (Some(c), Some(n)) = (
                            s(h, "color"),
                            h.get("count").and_then(Value::as_i64),
                        ) {
                            let cl = c.to_lowercase();
                            if cl != "any" && cl != "wild" && cl != "gray" && cl != "all" {
                                *needs.entry(cl).or_default() += n;
                            }
                        }
                    }
                    break;
                }
            }
        }
        let blade_score = |c: &Value| -> i64 {
            let waited = c.get("in_wait").and_then(Value::as_bool).unwrap_or(false);
            let mut v: i64 = if waited { 0 } else { 1_000_000 };
            if let Some(list) = c.get("blade_hearts").and_then(Value::as_array) {
                for h in list {
                    if let Some(col) = h.as_str() {
                        v += needs.get(&col.to_lowercase()).copied().unwrap_or(0) * 100;
                    }
                }
            }
            v + card_score(c)
        };
        let mut cands: Vec<&Value> = cands_all.iter().collect();
        cands.sort_by(|a, b| blade_score(b).cmp(&blade_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // activate_members_pick: handler accepts member_id/member_ids[0]/
    // card_id/slot and skip. Genuine Tier-4 first (live-start scan in
    // clone, bot scores the native activate-target choice); dict
    // adapter fallback. (Manual leaf mutation tied earlier; native
    // pending-choice scoring is the grant-hearts-proven path.)
    if ptype == "activate_members_pick" {
        let cands_all: Vec<Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .cloned()
            .collect();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_live_start_target(cache, req, prompt, &cands_all, false) {
                log::debug!("[llcg-livesim] activate genuine sim picked {id}");
                return Ok(json!({ "member_id": id }));
            }
            log::debug!("[llcg-livesim] activate genuine sim unavailable, adapter fallback");
        }
        let mut cands: Vec<&Value> = cands_all.iter().collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "member_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // activate_wr_member_pick (Shizuku bp3-003 on-enter): steps
    // pick_member {card_id} -> pick_ability {choice:"<idx>"} ->
    // pick_discard {discard_ids}. pick_member via genuine debut-scan
    // sim (bot scores native WR-pick choice); pick_discard pays the
    // exact count cheapest-first (was unmapped). pick_ability falls
    // through to the generic string-choice branch (first index).
    if ptype == "activate_wr_member_pick" {
        if step == "pick_discard" {
            let need = prompt
                .get("discard_count")
                .and_then(Value::as_u64)
                .unwrap_or(1) as usize;
            let hand: Vec<Value> = seat_player
                .get("hand")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut ranked: Vec<&Value> = hand.iter().collect();
            ranked.sort_by_key(|c| card_score(c));
            let ids: Vec<String> = ranked
                .iter()
                .take(need)
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
            return Ok(json!({ "discard_ids": ids }));
        }
        if step == "pick_member" || step.is_empty() {
            let cands_all: Vec<Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .cloned()
                .collect();
            if let Some(cache) = cache.as_deref_mut() {
                if let Some(id) = simulate_live_start_target(cache, req, prompt, &cands_all, true)
                {
                    log::debug!("[llcg-livesim] wr-activate genuine sim picked {id}");
                    return Ok(json!({ "card_id": id }));
                }
                log::debug!("[llcg-livesim] wr-activate genuine sim unavailable, adapter fallback");
            }
            let mut ranked: Vec<&Value> = cands_all.iter().collect();
            ranked.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
            if let Some(c0) = ranked.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
    }
    // hs_leave_play_wr_slot (Sayaka activated): handler reads
    // {card_id} (WR member to play into source's slot, prepaid).
    // Genuine Tier-4 first (clone-execute the activation, bot
    // scores the native WR-pick choice); dict adapter fallback.
    if ptype == "hs_leave_play_wr_slot" {
        let cands_all: Vec<Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .cloned()
            .collect();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_activation_target(cache, req, prompt, &cands_all) {
                log::debug!("[llcg-actsim] hs-leave genuine sim picked {id}");
                return Ok(json!({ "card_id": id }));
            }
            log::debug!("[llcg-actsim] hs-leave genuine sim unavailable, adapter fallback");
        }
        let mut ranked: Vec<&Value> = cands_all.iter().collect();
        ranked.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = ranked.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // sbp6_leave_play_wr_slot (activated_leave_play_wr_same_slot):
    // confirm step pays nothing yet (handler pays ability.cost at
    // pick and throws if unaffordable) — decline cleanly when
    // unaffordable. Pick step: genuine clone-execute (bot scores
    // native WR pick; source removed from clone WR pool as in
    // hs_leave), fallback strongest {card_id}.
    if ptype == "sbp6_leave_play_wr_slot" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        if step == "pick" {
            let cands_all: Vec<Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .cloned()
                .collect();
            if let Some(cache) = cache.as_deref_mut() {
                if let Some(id) = simulate_activation_target(cache, req, prompt, &cands_all) {
                    log::debug!("[llcg-actsim] sbp6-leave genuine sim picked {id}");
                    return Ok(json!({ "card_id": id }));
                }
                log::debug!("[llcg-actsim] sbp6-leave genuine sim unavailable, adapter fallback");
            }
            let mut ranked: Vec<&Value> = cands_all.iter().collect();
            ranked.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
            if let Some(c0) = ranked.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        } else {
            let cost = ab.get("cost").and_then(Value::as_i64).unwrap_or(2);
            let active = seat_player
                .get("energy_zone")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                        .count() as i64
                });
            let wr_has_member = seat_player
                .get("waiting_room")
                .and_then(Value::as_array)
                .map_or(false, |a| {
                    a.iter().any(|c| {
                        s(c, "card_type_en") == Some("Member")
                            || s(c, "card_type") == Some("メンバー")
                    })
                });
            let yes = active >= cost && wr_has_member;
            return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
        }
    }
    // pick_judge_success_live: handler reads {card_id} only and places
    // that Live in Success (leftovers go to WR). Highest characteristic
    // score wins (their CPU enrichment sorts by score desc; the Tier-4
    // leaf measured tied live-vs-live, first candidate won).
    if ptype == "pick_judge_success_live" {
        let mut cands: Vec<&Value> = candidates
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            (i64_of(b, "score"), card_score(b)).cmp(&(i64_of(a, "score"), card_score(a)))
        });
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // pick_wr_leave_stage_add: handler reads {card_id} only; the picked
    // WR card goes to hand and the source Member leaves Stage to WR.
    // pick_count == 0 takes the NO_CARD_NEEDED path (no card sent).
    // With activate_energy_if_score_min, a qualifying group Live also
    // activates Energy for free — strictly beneficial, pick it first.
    // Remaining cases fall through to the Tier-4 sim gate below.
    if ptype == "pick_wr_leave_stage_add" {
        if prompt.get("pick_count").and_then(Value::as_i64) == Some(0) {
            return Ok(json!({}));
        }
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let min_score = ab
            .get("activate_energy_if_score_min")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if min_score > 0 {
            let group = s(&ab, "group").unwrap_or("");
            let mut lives: Vec<&Value> = candidates
                .iter()
                .filter(|c| {
                    let is_live = s(c, "card_type_en") == Some("Live")
                        || s(c, "card_type") == Some("ライブ");
                    if !is_live || i64_of(c, "score") < min_score {
                        return false;
                    }
                    if s(c, "instance_id").map_or(false, |id| {
                        Some(id) == failed_instance.as_deref()
                    }) {
                        return false;
                    }
                    group.is_empty()
                        || s(c, "group") == Some(group)
                        || s(c, "subunit") == Some(group)
                        || c.get("subunits")
                            .and_then(Value::as_array)
                            .map_or(false, |a| {
                                a.iter().any(|v| v.as_str() == Some(group))
                            })
                })
                .collect();
            lives.sort_by(|a, b| {
                (i64_of(b, "score"), card_score(b)).cmp(&(i64_of(a, "score"), card_score(a)))
            });
            if let Some(c0) = lives.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
    }
    // wait_members_pick: draw per waited member — wait the weakest
    // contributors (blade+hearts ascending), up to max_members.
    if ptype == "wait_members_pick" {
        let n = prompt
            .get("max_members")
            .and_then(Value::as_u64)
            .unwrap_or(3) as usize;
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let mut members: Vec<&Value> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        members.sort_by_key(|c| i64_of(c, "blade") + hearts_of(c));
        let ids: Vec<String> = members
            .iter()
            .take(n)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "member_ids": ids }));
        }
    }
    // opponent_text_answer: handler reads {answer_text} and classifies
    // it (classifyOpponentTextAnswer, effects.php:7576). Answer with the
    // text classifying to the most-preferred EXISTING choice key:
    // Ai Scream ("What do you like?"): you > choco_mint > other;
    // Emma ("Do you want an Emma Punch?"): please > other; else other.
    if ptype == "opponent_text_answer" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let aprompt = s(&ab, "prompt").unwrap_or("").to_string();
        let keys: Vec<String> = ab
            .get("choices")
            .and_then(Value::as_object)
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        let prefs: &[(&str, &str)] = if aprompt == "What do you like?" {
            &[("you", "you"), ("choco_mint", "chocolate mint"), ("other", "zzz")]
        } else if aprompt == "Do you want an Emma Punch?" {
            &[("please", "please"), ("other", "zzz")]
        } else {
            &[("other", "zzz")]
        };
        for (key, text) in prefs {
            if keys.iter().any(|k| k == key) {
                return Ok(json!({ "answer_text": text }));
            }
        }
        return Ok(json!({ "answer_text": "zzz" }));
    }
    // Formation-change assign step: one slot answer per queued member.
    // Keeping each member in its current area is always legal (and the
    // safe default); the handler tracks remaining target slots itself.
    // Covers the bp7 subunit-blade variant (same assign flow).
    if ptype.contains("formation_change") && step == "assign" {
        let queue = arr(prompt, "assign_queue");
        let idx = prompt.get("assign_index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let current = queue.get(idx).cloned().unwrap_or(Value::Null);
        let remaining: Vec<String> = arr(prompt, "target_slots")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let dest = s(&current, "slot")
            .or_else(|| s(&current, "from_slot"))
            .filter(|sl| remaining.iter().any(|r| r == sl))
            .map(str::to_string)
            .or_else(|| remaining.first().cloned());
        if let Some(dest) = dest {
            return Ok(json!({ "slot": dest }));
        }
    }
    // spbp5_mill_swap_pick: {choice:"<slot>"} position change after
    // mill — empty destination preferred, else weakest occupant
    // (generic slot branch takes first offered choice).
    if ptype == "spbp5_mill_swap_pick" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let mut pick: Option<String> = None;
        for pref in ["center", "left", "right"] {
            if choices.iter().any(|c| c == pref)
                && stage.get(pref).map_or(true, Value::is_null)
            {
                pick = Some(pref.to_string());
                break;
            }
        }
        if pick.is_none() {
            let mut occ: Vec<(i64, i64, String)> = choices
                .iter()
                .filter(|c| ["left", "center", "right"].contains(&c.as_str()))
                .filter_map(|sl| {
                    let cell = stage.get(sl.as_str())?;
                    if cell.is_null() {
                        None
                    } else {
                        Some((
                            i64_of(cell, "blade") + i64_of(cell, "live_blade_bonus"),
                            i64_of(cell, "cost"),
                            sl.clone(),
                        ))
                    }
                })
                .collect();
            occ.sort();
            pick = occ.first().map(|(_, _, sl)| sl.clone());
        }
        if let Some(slot) = pick {
            return Ok(json!({ "choice": slot }));
        }
    }
    // activated_swap_area_pick: handler reads {choice:"<slot>"} only.
    // Prefer an empty destination (center first), else swap with the
    // weakest occupant (blade+bonus, then cost).
    if ptype == "activated_swap_area_pick" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let dests: Vec<String> = choices
            .iter()
            .filter(|c| ["left", "center", "right"].contains(&c.as_str()))
            .cloned()
            .collect();
        let mut pick: Option<String> = None;
        for pref in ["center", "left", "right"] {
            if dests.iter().any(|d| d == pref)
                && stage.get(pref).map_or(true, Value::is_null)
            {
                pick = Some(pref.to_string());
                break;
            }
        }
        if pick.is_none() {
            let mut occ: Vec<(i64, i64, String)> = dests
                .iter()
                .filter_map(|sl| {
                    let cell = stage.get(sl.as_str())?;
                    if cell.is_null() {
                        None
                    } else {
                        Some((
                            i64_of(cell, "blade") + i64_of(cell, "live_blade_bonus"),
                            i64_of(cell, "cost"),
                            sl.clone(),
                        ))
                    }
                })
                .collect();
            occ.sort();
            pick = occ.first().map(|(_, _, sl)| sl.clone());
        }
        if let Some(slot) = pick {
            return Ok(json!({ "choice": slot }));
        }
    }
    // live_success_pick_energy_or_member: choices energy/member/
    // both/skip (creator order puts energy first — generic takes
    // energy only and loses the free member add). Prefer both,
    // then member (WR->hand) over energy-to-wait.
    if ptype == "live_success_pick_energy_or_member" {
        let wr_has_member = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map_or(false, |a| {
                a.iter().any(|c| {
                    s(c, "card_type_en") == Some("Member")
                        || s(c, "card_type") == Some("メンバー")
                })
            });
        let pick = if choices.iter().any(|c| c == "both") {
            "both"
        } else if wr_has_member && choices.iter().any(|c| c == "member") {
            "member"
        } else if choices.iter().any(|c| c == "energy") {
            "energy"
        } else {
            "skip"
        };
        return Ok(json!({ "choice": pick }));
    }
    // Swap-area on enter: move the entered member to an empty area
    // (center preferred), else swap with the weakest occupant.
    if ptype == "optional_swap_area_on_enter" || ptype == "on_enter_draw_swap_area" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let source_id = s(prompt, "source_id").unwrap_or("");
        let from = s(prompt, "source_slot").map(str::to_string).or_else(|| {
            ["left", "center", "right"].iter().find_map(|sl| {
                let cell = stage.get(*sl)?;
                if !cell.is_null() && s(cell, "instance_id") == Some(source_id) {
                    Some(sl.to_string())
                } else {
                    None
                }
            })
        });
        let mut allowed: Vec<String> = choices
            .iter()
            .filter(|c| c.as_str() != "skip")
            .cloned()
            .collect();
        if allowed.is_empty() {
            // on_enter_draw_swap_area carries prompt.slots, no choices;
            // its handler reads $choice only and requires choice ∈ slots.
            allowed = arr(prompt, "slots")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
        }
        let mut pick: Option<String> = None;
        if allowed.iter().any(|c| c == "center")
            && from.as_deref() != Some("center")
            && stage.get("center").map_or(true, Value::is_null)
        {
            pick = Some("center".to_string());
        }
        if pick.is_none() {
            for sl in &allowed {
                if Some(sl.as_str()) == from.as_deref() {
                    continue;
                }
                if stage.get(sl.as_str()).map_or(true, Value::is_null) {
                    pick = Some(sl.clone());
                    break;
                }
            }
        }
        if pick.is_none() {
            let mut occ: Vec<(i64, i64, String)> = allowed
                .iter()
                .filter(|sl| Some(sl.as_str()) != from.as_deref())
                .filter_map(|sl| {
                    let cell = stage.get(sl.as_str())?;
                    if cell.is_null() {
                        None
                    } else {
                        Some((
                            i64_of(cell, "blade") + i64_of(cell, "live_blade_bonus"),
                            i64_of(cell, "cost"),
                            sl.clone(),
                        ))
                    }
                })
                .collect();
            occ.sort();
            pick = occ.first().map(|(_, _, sl)| sl.clone());
        }
        let choice = pick
            .filter(|sl| allowed.iter().any(|c| c == sl))
            .unwrap_or_else(|| "skip".to_string());
        return Ok(json!({ "choice": choice }));
    }
    // ssd1_play_wr_empty: pick_wr reads {card_id} (or skip); pay_cost
    // variant is charged at pick_slot. Generic rotation switches to
    // {card_ids} after a rejection, which this handler ignores —
    // always answer card_id here. Skip cleanly when Energy cannot
    // cover pay_cost (pick_slot would throw "Need $cost active").
    if ptype == "ssd1_play_wr_empty" && step == "pick_wr" {
        let pay_cost = prompt
            .get("pay_cost")
            .and_then(Value::as_i64)
            .or_else(|| {
                prompt
                    .get("ability")
                    .and_then(|a| a.get("cost"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(0);
        if pay_cost > 0 {
            let active = seat_player
                .get("energy_zone")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                        .count() as i64
                });
            if active < pay_cost {
                return Ok(json!({ "choice": "skip" }));
            }
        }
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // Slot-placement step (ssd1_play_wr_empty pick_slot et al.): the
    // handler reads data.slot / choice against prompt.slots  Ea card
    // pick here loops "Choose an empty Stage area" forever.
    if step == "pick_slot" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let slots = arr(prompt, "slots");
        let pick = slots
            .iter()
            .filter_map(Value::as_str)
            .find(|sl| stage.get(*sl).map_or(true, Value::is_null))
            .or_else(|| slots.first().and_then(Value::as_str));
        if let Some(slot) = pick {
            return Ok(json!({ "slot": slot }));
        }
    }
    // Opponent-stage wait picks: payload is slots[] (or member_ids[]),
    // candidates capped by printed cost/blade/hearts. As the chooser we
    // wait their strongest legal member; forced to pick our own
    // (opp_chooses) we sacrifice the weakest.
    if ptype == "wait_opponent_stage_pick" {
        let opp_chooses = prompt
            .get("opp_chooses")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || prompt
                .get("ability")
                .and_then(|a| a.get("opp_chooses"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let max_of = |keys: &[&str]| -> Option<i64> {
            for k in keys {
                if let Some(v) = prompt.get(*k).and_then(Value::as_i64) {
                    return Some(v);
                }
                if let Some(v) = prompt
                    .get("ability")
                    .and_then(|a| a.get(*k))
                    .and_then(Value::as_i64)
                {
                    return Some(v);
                }
            }
            None
        };
        let max_cost = max_of(&["max_cost"]).unwrap_or(i64::MAX);
        let max_blade = max_of(&["max_original_blade", "max_original_blades"]);
        let max_hearts = max_of(&["max_original_hearts"]);
        let pick_count = prompt_pick_count(prompt, 1);
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                i64_of(c, "cost") <= max_cost
                    && max_blade.map_or(true, |m| i64_of(c, "blade") <= m)
                    && max_hearts.map_or(true, |m| hearts_of(c) <= m)
            })
            .collect();
        cands.sort_by_key(|c| {
            let v = i64_of(c, "blade") * 2 + hearts_of(c);
            if opp_chooses { v } else { -v }
        });
        let slots: Vec<String> = cands
            .iter()
            .take(pick_count.max(1))
            .filter_map(|c| s(c, "slot").map(str::to_string))
            .collect();
        if !slots.is_empty() {
            return Ok(json!({ "slots": slots }));
        }
    }
    // Deck-bottom discard steps (sbp5_draw_deck_bottom et al.): pay with
    // the cheapest hand cards as discard_ids  Enever a scored best-pick.
    // Success-live swap steps (their CPU: surrender weakest success,
    // take strongest WR Live).
    if step == "pick_success_live" || step == "pick_wr_live" {
        let mut cands = candidates.clone();
        if cands.is_empty() {
            cands = collect_candidates(prompt);
        }
        if step == "pick_success_live" {
            cands.sort_by_key(|c| i64_of(c, "score"));
        } else {
            cands.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
        }
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // sbp5_pick_yell_members: handler reads {card_ids} only
    // (1..=max_pick). Generic single-pick sends {card_id} at
    // max_pick==1 -> handler throws. Always send card_ids.
    if ptype == "sbp5_pick_yell_members" {
        let max_pick = prompt
            .get("max_pick")
            .and_then(Value::as_i64)
            .unwrap_or(2)
            .max(1) as usize;
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let ids: Vec<String> = cands
            .iter()
            .take(max_pick)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "card_ids": ids }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    if ptype == "live_success_pick_yell_live" {
        // Chosen Yell Live goes to hand — take the highest-score one
        // (was: first candidate in list order).
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            (i64_of(b, "score"), card_score(b)).cmp(&(i64_of(a, "score"), card_score(a)))
        });
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // WR/yell-pool Live deck-bottom picks: handler reads {card_id} for
    // a single Live to bury on deck bottom (skip allowed). Bury the
    // weakest Live. NOTE: must precede the sbp5 branch — the old
    // `contains("deck_bottom")` catch-all sent hand discard_ids here
    // and looped on "Choose a Live card".
    if ptype == "live_success_yell_live_deck_bottom"
        || ptype == "optional_wr_live_deck_bottom"
    {
        let mut cands: Vec<&Value> = candidates
            .iter()
            .filter(|c| {
                let is_live = s(c, "card_type_en") == Some("Live")
                    || s(c, "card_type") == Some("ライブ");
                is_live
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            (i64_of(a, "score"), card_score(a)).cmp(&(i64_of(b, "score"), card_score(b)))
        });
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        if ptype == "optional_wr_live_deck_bottom" {
            return Ok(json!({ "choice": "skip" }));
        }
    }
    if ptype == "sbp5_draw_deck_bottom" {
        let need = prompt_pick_count(prompt, 1);
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<&Value> = hand.iter().collect();
        ranked.sort_by_key(|c| card_score(c));
        let ids: Vec<String> = ranked
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "discard_ids": ids }));
        }
    }
    // optional_wait_mus_hearts pick_member + wait_other_group_draw:
    // handlers read SINGULAR {member_id} (PromptResolver.php:3643,
    // nijigasaki_effects.php:1321); the shared wait branch below would
    // send {member_ids} -> throw loop. Wait the weakest contributor.
    if (ptype == "optional_wait_mus_hearts" && step == "pick_member")
        || ptype == "wait_other_group_draw"
    {
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let mut members: Vec<&Value> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        members.sort_by_key(|c| i64_of(c, "blade") + hearts_of(c));
        if let Some(m0) = members.first() {
            if let Some(id) = s(m0, "instance_id") {
                return Ok(json!({ "member_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_wait_group_member_blade pick_member step: handler reads a
    // SINGULAR {member_id} (or slot) — the generic wait branch below would
    // send {member_ids} and loop on "Choose a Member on Stage". Waiting a
    // member sacrifices its contributions for a blade grant, so sacrifice
    // the weakest candidate (respecting rejection rotation).
    if ptype == "optional_wait_group_member_blade" && step == "pick_member" {
        // Tier-4 first: leaf-score each candidate waited in the clone.
        if let Some(cache) = cache.as_deref_mut() {
            let cands = arr(prompt, "stage_members").to_vec();
            if let Some(id) = simulate_pick_choice(cache, req, prompt, &cands) {
                if Some(id.as_str()) != failed_instance.as_deref() {
                    return Ok(json!({ "member_id": id }));
                }
            }
        }
        let mut members: Vec<&Value> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        members.sort_by_key(|c| {
            let hearts: i64 = c
                .get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                });
            i64_of(c, "blade") * 2 + hearts
        });
        if let Some(m) = members.first() {
            if let Some(mid) = s(m, "instance_id") {
                return Ok(json!({ "member_id": mid }));
            }
        }
    }
    // optional_wait_up_to_group_live_score pick_members step: waiting
    // members trades their contributions for +score_per live score
    // each. Tier-4 subset sim (wait + score mod in clone) was measured
    // to return the empty subset — the Pass leaf does not value the
    // live-score modifier at live-start — so use a dict heuristic:
    // wait the weakest contributors first (blade + hearts ascending),
    // up to max_wait. (Generic branch below waits the first max_wait
    // in list order — including strong members whose hearts the live
    // still needs.)
    if ptype == "optional_wait_up_to_group_live_score" && step == "pick_members" {
        let max_wait = prompt
            .get("max_wait")
            .and_then(Value::as_i64)
            .or_else(|| {
                prompt
                    .get("ability")
                    .and_then(|a| a.get("max_wait"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(3)
            .max(0) as usize;
        let mut members: Vec<&Value> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        members.sort_by_key(|c| i64_of(c, "blade") + hearts_of(c));
        let ids: Vec<String> = members
            .iter()
            .take(max_wait)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "member_ids": ids }));
    }
    // Stage-member multi-picks (optional_wait_up_to_* pick_members step):
    // payload is member_ids, count = up to max_wait/max_members.
    // optional_wait_group_member_draw_discard is excluded: its pick_member
    // step reads singular {member_id} (dedicated branch below; T182 pinned).
    if step == "pick_members"
        || (ptype.contains("wait")
            && ptype != "optional_wait_group_member_draw_discard"
            && prompt.get("stage_members").is_some())
    {
        let members = arr(prompt, "stage_members");
        if !members.is_empty() {
            let n = prompt
                .get("max_wait")
                .and_then(Value::as_u64)
                .or_else(|| prompt.get("max_members").and_then(Value::as_u64))
                .unwrap_or(members.len() as u64) as usize;
            let ids: Vec<String> = members
                .iter()
                .take(n.max(1))
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
            if !ids.is_empty() {
                return Ok(json!({ "member_ids": ids }));
            }
        }
    }

    // optional_live_start: yes/no wrapper around an inner ability type.
    // Handler contract (PromptResolver optional_live_start):
    // - exact discard count unless max_discard > 0 (then <= max);
    // - optional_discard_same_group: all discards share one `group`;
    // - optional_discard_named: discards must match ability.names
    //   (name_en/name contains, &-parts; or include_self source card);
    // - needs_pay (ability.type == optional_pay_energy): data.pay must
    //   be true and active Energy >= pay_cost or the inner resolve throws.
    // Generic yes/no below violates all four (always yes, cheapest any).
    if ptype == "optional_live_start" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let ab_type = s(&ab, "type").unwrap_or("").to_string();
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        let needs_pay = prompt.get("needs_pay").and_then(Value::as_bool).unwrap_or(false)
            || ab_type == "optional_pay_energy";
        let pay_cost = prompt
            .get("pay_cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("cost").and_then(Value::as_i64))
            .unwrap_or(0);
        if needs_pay && active < pay_cost {
            return Ok(json!({ "choice": "no" }));
        }
        let mut need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(0)
            .max(0) as usize;
        let mut max_discard = prompt
            .get("max_discard")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_discard").and_then(Value::as_i64))
            .unwrap_or(0)
            .max(0) as usize;
        if ab_type == "optional_discard_named"
            && ab.get("exact_total").and_then(Value::as_bool).unwrap_or(false)
        {
            need = ab.get("exact_total").and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
            max_discard = 0;
        }
        // Materialize the discard set handler-side rules accept.
        let mut ranked_hand: Vec<&Value> = hand.iter().collect();
        ranked_hand.sort_by_key(|c| card_score(c));
        let ids: Option<Vec<String>> = if ab_type == "optional_discard_same_group" && need > 0 {
            // Largest single-group pool (cheapest members first); the
            // pool can be any one group with >= need cards.
            let mut groups: std::collections::HashMap<String, Vec<&Value>> =
                std::collections::HashMap::new();
            for c in hand.iter() {
                if let Some(g) = s(c, "group") {
                    if !g.is_empty() {
                        groups.entry(g.to_string()).or_default().push(c);
                    }
                }
            }
            let mut pools: Vec<Vec<&Value>> = groups.into_values().collect();
            pools.sort_by_key(|p| std::cmp::Reverse(p.len()));
            pools
                .iter()
                .find(|p| p.len() >= need)
                .map(|p| {
                    let mut v: Vec<&Value> = p.iter().copied().collect();
                    v.sort_by_key(|c| card_score(c));
                    v.iter()
                        .take(need)
                        .filter_map(|c| s(c, "instance_id").map(str::to_string))
                        .collect()
                })
        } else if ab_type == "optional_discard_named" {
            let names: Vec<String> = ab
                .get("names")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let include_self = ab.get("include_self").and_then(Value::as_bool).unwrap_or(false);
            let source_id = s(prompt, "source_id").unwrap_or("");
            let matches: Vec<&Value> = ranked_hand
                .iter()
                .filter(|c| {
                    let name_ok = ["name_en", "name"].iter().any(|k| {
                        let label = s(c, k).unwrap_or("");
                        !label.is_empty()
                            && names.iter().any(|n| {
                                !n.is_empty()
                                    && (label == n.as_str()
                                        || label.contains(n.as_str())
                                        || label
                                            .split(|ch| ch == '&' || ch == '＆')
                                            .any(|part| part.trim() == n.as_str()))
                            })
                    });
                    let self_ok = include_self
                        && !source_id.is_empty()
                        && s(c, "instance_id") == Some(source_id);
                    name_ok || self_ok
                })
                .copied()
                .collect();
            let take_n = if max_discard > 0 { need.min(max_discard) } else { need };
            if matches.len() < take_n {
                None
            } else {
                Some(
                    matches
                        .iter()
                        .take(take_n)
                        .filter_map(|c| s(c, "instance_id").map(str::to_string))
                        .collect(),
                )
            }
        } else if need > 0 {
            let take_n = if max_discard > 0 {
                need.min(max_discard).min(hand.len())
            } else if hand.len() >= need {
                need
            } else {
                return Ok(json!({ "choice": "no" }));
            };
            Some(
                ranked_hand
                    .iter()
                    .take(take_n)
                    .filter_map(|c| s(c, "instance_id").map(str::to_string))
                    .collect(),
            )
        } else {
            Some(Vec::new())
        };
        let Some(ids) = ids else {
            return Ok(json!({ "choice": "no" }));
        };
        let mut data = json!({ "choice": "yes" });
        if needs_pay {
            data["pay"] = json!(true);
        }
        if !ids.is_empty() {
            data["discard_ids"] = json!(ids);
        }
        return Ok(data);
    }
    // mandatory_discard_group_branch: exact discard; the LAST
    // discarded card's group selects the branch (group -> look/reveal
    // pick, else add-from-WR). Steer: cheapest group card goes last
    // when one is held (look-reveal branch dominates); else cheapest.
    if ptype == "mandatory_discard_group_branch" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(0) as usize;
        let group = s(&ab, "group").unwrap_or("μ's").to_string();
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<&Value> = hand.iter().collect();
        ranked.sort_by_key(|c| card_score(c));
        let is_group = |c: &Value| {
            s(c, "group") == Some(group.as_str()) || s(c, "subunit") == Some(group.as_str())
        };
        let group_pick = ranked.iter().find(|c| is_group(c)).and_then(|c| s(c, "instance_id").map(str::to_string));
        let mut ids: Vec<String> = Vec::new();
        if let Some(gid) = group_pick {
            if need > 0 {
                for c in ranked.iter() {
                    if ids.len() + 1 >= need {
                        break;
                    }
                    if let Some(id) = s(c, "instance_id") {
                        if id != gid.as_str() {
                            ids.push(id.to_string());
                        }
                    }
                }
                ids.push(gid);
            }
        } else {
            ids = ranked
                .iter()
                .take(need)
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
        }
        return Ok(json!({ "discard_ids": ids }));
    }
    // live_start_pay_or_discard: choices pay/discard (no yes/no).
    // Handler throws 'Invalid choice' without {choice}; generic
    // discard path sends discard_ids only. Pay when affordable
    // (energy returns next turn; discarded cards are gone), else
    // discard min(discard_count, hand) cheapest.
    if ptype == "live_start_pay_or_discard" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let pay_cost = prompt
            .get("pay_cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("cost").and_then(Value::as_i64))
            .unwrap_or(2);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        if active >= pay_cost {
            return Ok(json!({ "choice": "pay" }));
        }
        let need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let take_n = need.min(hand.len());
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        let ids: Vec<String> = ranked.iter().take(take_n).map(|(_, id)| id.clone()).collect();
        return Ok(json!({ "choice": "discard", "discard_ids": ids }));
    }
    // live_start_unless_discard_return_energy: discard OR return 1
    // Energy (or skip). Prefer returning energy (cards are
    // permanent loss); discard exact count cheapest otherwise.
    if ptype == "live_start_unless_discard_return_energy" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let zone_n = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| a.len());
        if zone_n > 0 {
            return Ok(json!({ "choice": "return_energy" }));
        }
        let need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if hand.len() < need {
            return Ok(json!({ "choice": "skip" }));
        }
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        let ids: Vec<String> = ranked.iter().take(need).map(|(_, id)| id.clone()).collect();
        return Ok(json!({ "choice": "discard", "discard_ids": ids }));
    }
    // pick_member_grant_hearts: genuine Tier-4 simulation first
    // (clone-execute the source activation, bot scores the native
    // pending target choice); dict-ranked adapter fallback. Handler
    // reads member_id first, then member_ids[0] / card_id / slot.
    if ptype == "pick_member_grant_hearts" {
        let cands: Vec<Value> = candidates
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .cloned()
            .collect();
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_live_start_target(cache, req, prompt, &cands, false) {
                log::debug!("[llcg-livesim] genuine sim picked {id}");
                return Ok(json!({ "member_id": id }));
            }
            log::debug!("[llcg-livesim] genuine sim unavailable, adapter fallback");
        }
        let mut ranked: Vec<&Value> = cands.iter().collect();
        ranked.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = ranked.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "member_id": id }));
            }
        }
    }
    // optional_success_live_swap: confirm -> pick_hand_live ->
    // pick_success_live. Net effect: hand Live enters Success,
    // chosen Success returns to hand — swap only on score gain
    // (best hand Live > weakest Success). pick_success_live step
    // uses the ascending-score branch above (surrender weakest).
    if ptype == "optional_success_live_swap" {
        let is_live = |c: &Value| {
            s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
        };
        let hand_best = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter(|c| is_live(c))
                    .map(|c| i64_of(c, "score"))
                    .max()
            })
            .flatten();
        let success_worst = seat_player
            .get("success_lives")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|c| i64_of(c, "score")).min())
            .flatten();
        if step == "pick_hand_live" {
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by(|a, b| {
                (i64_of(b, "score"), card_score(b)).cmp(&(i64_of(a, "score"), card_score(a)))
            });
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
        // confirm (or any other step): accept only on strict gain.
        let gain = match (hand_best, success_worst) {
            (Some(h), Some(s)) => h > s,
            _ => false,
        };
        return Ok(json!({ "choice": if gain { "yes" } else { "no" } }));
    }
    // sbp6_swap_stage_wr_member confirm: handler pays
    // energy_cost (ability.energy_cost ?? cost) then requires
    // discard_ids exactly 1 — prompt carries neither field, so
    // generic yes throws and generic no ignores affordability.
    // Accept iff affordable + hand non-empty, cheapest discard.
    if ptype == "sbp6_swap_stage_wr_member" && (step == "confirm" || step.is_empty()) {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let energy_cost = ab
            .get("energy_cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("cost").and_then(Value::as_i64))
            .unwrap_or(0);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if active < energy_cost || hand.is_empty() {
            return Ok(json!({ "choice": "no" }));
        }
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        if let Some((_, id)) = ranked.first() {
            return Ok(json!({ "choice": "yes", "discard_ids": [id.clone()] }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // opp_may_discard_or_modifier: responder may discard exactly 1
    // LIVE card or opponent gains +score. Prompt carries no
    // discard_count — generic yes sends no ids (handler throws) and
    // generic no triggers at hand<=3 regardless of Lives held.
    // Discard weakest Live iff holding 2+ Lives.
    if ptype == "opp_may_discard_or_modifier" {
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut lives: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
            })
            .collect();
        if lives.len() >= 2 {
            lives.sort_by_key(|c| i64_of(c, "score"));
            if let Some(id) = lives.first().and_then(|c| s(c, "instance_id")) {
                return Ok(json!({ "choice": "yes", "discard_ids": [id] }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // reveal_live_opp_discard_or_blade: responder discards exactly
    // 1 ANY card or source gains +blade_amount. Same missing-count
    // generic bug. Discard cheapest iff holding 2+ cards.
    if ptype == "reveal_live_opp_discard_or_blade" {
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if hand.len() >= 2 {
            let mut ranked: Vec<(i64, String)> = hand
                .iter()
                .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
                .collect();
            ranked.sort_by_key(|(sc, _)| *sc);
            if let Some((_, id)) = ranked.first() {
                return Ok(json!({ "choice": "yes", "discard_ids": [id.clone()] }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // look_top_optional_wr: prompt carries the looked top_card.
    // Own deck: mill iff weaker than hand average (digging); opp
    // deck: mill iff strong (deny their draw). Generic always-yes
    // mills good own cards blindly.
    if ptype == "look_top_optional_wr" {
        let top = prompt
            .get("top_card")
            .cloned()
            .filter(|v| !v.is_null())
            .or_else(|| arr(prompt, "looked_cards").first().cloned());
        let mine = s(prompt, "target").map_or(true, |t| t == req.seat.as_str());
        let yes = match top {
            Some(top) => {
                let score = card_score(&top);
                if mine {
                    let hand: Vec<Value> = seat_player
                        .get("hand")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if hand.is_empty() {
                        score < 4
                    } else {
                        let avg = hand.iter().map(|c| card_score(c)).sum::<i64>()
                            / hand.len() as i64;
                        score < avg
                    }
                } else {
                    score >= 6
                }
            }
            None => false,
        };
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // sbp6_live_start_pay_member_score pay step: pay 2 Energy or
    // discard exactly 2. Generic first-choice energy throws when
    // unaffordable; discard cheapest pair instead.
    if ptype == "sbp6_live_start_pay_member_score" && step == "pay" {
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        if active >= 2 {
            return Ok(json!({ "choice": "energy" }));
        }
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<(i64, String)> = hand
            .iter()
            .filter_map(|c| s(c, "instance_id").map(|id| (card_score(c), id.to_string())))
            .collect();
        ranked.sort_by_key(|(sc, _)| *sc);
        let ids: Vec<String> = ranked.iter().take(2).map(|(_, id)| id.clone()).collect();
        return Ok(json!({ "choice": "discard", "discard_ids": ids }));
    }
    // sbp6_pick_members_live_score: handler reads {card_ids} only
    // (1..=max_pick) — always card_ids even at max_pick==1.
    if ptype == "sbp6_pick_members_live_score" {
        let max_pick = prompt
            .get("max_pick")
            .and_then(Value::as_i64)
            .unwrap_or(2)
            .max(1) as usize;
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let ids: Vec<String> = cands
            .iter()
            .take(max_pick)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "card_ids": ids }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // wait_pick_member_grant_live_score: handler reads {slot} only
    // and requires an ACTIVE member. Wait the weakest active member
    // (equal +score, least contribution lost).
    if ptype == "wait_pick_member_grant_live_score" {
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                !c.get("in_wait").and_then(Value::as_bool).unwrap_or(false)
                    && s(c, "slot").is_some()
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "blade") + hearts_of(c));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // spbp5_wait_or_discard_activate choose step: wait self +
    // activate Energy (handler: any non-'wait' choice drops into
    // the discard branch — generic is_discard path hijacks this
    // step with discard_ids and pays the card cost needlessly).
    if ptype == "spbp5_wait_or_discard_activate" && step == "choose" {
        return Ok(json!({ "choice": "wait" }));
    }
    // sbp6_live_zone_deck_top_hearts: yes/no + candidates in one
    // prompt. Handler needs {card_id} on yes (weakest candidate to
    // deck top; bonus hearts are fixed regardless of pick). Generic
    // yes sends no card_id -> effect silently wasted.
    if ptype == "sbp6_live_zone_deck_top_hearts" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "score"));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "choice": "yes", "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // sbp6_yell_mill_extra_yell / auto_yell_mill_extra_yell: yes must
    // carry {card_ids} of mill candidates (handler filters+caps in
    // pool order). Generic yes sends no ids -> throw.
    if ptype == "sbp6_yell_mill_extra_yell" || ptype == "auto_yell_mill_extra_yell" {
        let ids: Vec<String> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if ids.is_empty() {
            return Ok(json!({ "choice": "no" }));
        }
        return Ok(json!({ "choice": "yes", "card_ids": ids }));
    }
    // spbp5_pay_energy_score: pay/skip choices; handler requires
    // {energy_count} >= 1 and pays that much (bonus per_energy
    // units). Generic sends bare {choice:"pay"} -> throw. Pay the
    // largest affordable multiple of per_energy; skip below one unit.
    if ptype == "spbp5_pay_energy_score" {
        let per_energy = prompt
            .get("per_energy")
            .and_then(Value::as_i64)
            .unwrap_or(4)
            .max(1);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                    .count() as i64
            });
        let paid = (active / per_energy) * per_energy;
        if paid >= per_energy {
            return Ok(json!({ "choice": "pay", "energy_count": paid }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // spbp5_energy_wait_opp_draw: yes puts 1 Energy into Wait but
    // opponent draws opp_draw cards. Accept only when free
    // (opp_draw == 0 and energy deck non-empty); generic
    // always-yes gifts the opponent cards.
    if ptype == "spbp5_energy_wait_opp_draw" {
        let opp_draw = prompt.get("opp_draw").and_then(Value::as_i64).unwrap_or(1);
        let deck_n = seat_player
            .get("energy_deck_count")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let yes = opp_draw <= 0 && deck_n > 0;
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // spbp5_wait_discard_surveil confirm: wait self + discard
    // ability.discard cards for look/reveal. Generic discard-name
    // rule (hand>3) declines winnable lines; accept iff hand covers.
    if ptype == "spbp5_wait_discard_surveil" && step == "confirm" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = ab.get("discard").and_then(Value::as_i64).unwrap_or(1).max(0) as usize;
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0, |a| a.len());
        return Ok(json!({ "choice": if hand_n >= need { "yes" } else { "no" } }));
    }
    // pick_live_match_success_heart: bonus hearts only when the
    // picked Live's name matches a Success Live name — prefer a
    // name-matching candidate over the strongest overall.
    if ptype == "pick_live_match_success_heart" {
        let success_names: Vec<String> = seat_player
            .get("success_lives")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|c| s(c, "name_en").map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            let am = s(a, "name_en").map_or(false, |n| success_names.iter().any(|s| s == n));
            let bm = s(b, "name_en").map_or(false, |n| success_names.iter().any(|s| s == n));
            bm.cmp(&am).then(card_score(b).cmp(&card_score(a)))
        });
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // pick_named_members_grant_hearts/blade pick_named step: only
    // NAMED candidates are legal (handler throws otherwise);
    // candidates carry named flags (creator) — filter to named,
    // strongest first, by {slot}.
    if (ptype == "pick_named_members_grant_hearts"
        || ptype == "pick_named_members_grant_blade")
        && step == "pick_named"
    {
        let named_list: Vec<String> = arr(prompt, "named_list")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let is_named = |c: &Value| -> bool {
            if c.get("named").and_then(Value::as_bool).unwrap_or(false) {
                return true;
            }
            let label = s(c, "name_en").unwrap_or("");
            !label.is_empty()
                && named_list
                    .iter()
                    .any(|n| label == n.as_str() || label.contains(n.as_str()))
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                is_named(c)
                    && s(c, "slot").is_some()
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pick_number_reveal_deck_top: pick_number {number} (0..=99)
    // then resolve_reveal confirm. Deck top identity is not used
    // (fairness: own order hidden) — median cost of our main deck
    // splits hand-vs-blade outcomes evenly. Was unmapped generic.
    if ptype == "pick_number_reveal_deck_top" {
        if step == "resolve_reveal" {
            return Ok(json!({ "choice": "yes" }));
        }
        let max_number = prompt
            .get("max_number")
            .and_then(Value::as_i64)
            .unwrap_or(99)
            .max(0);
        let mut num: i64 = 7;
        if let Some(cache) = cache.as_deref() {
            let mut costs: Vec<i64> = Vec::new();
            for no in &req.our_main {
                if let Some(c) = cache.templates.iter().find(|c| c.card_no == no.as_str()) {
                    costs.push(c.cost.map_or(0, |v| v as i64));
                }
            }
            if !costs.is_empty() {
                costs.sort();
                num = costs[costs.len() / 2];
            }
        }
        num = num.clamp(0, max_number);
        return Ok(json!({ "number": num }));
    }
    // pick_surveil_heart_threshold: handler reads {choice:"<instance_id>"}
    // against the surveil stash (card_id payloads silently skip).
    if ptype == "pick_surveil_heart_threshold" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "choice": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pick_same_name_member: handler reads {member_id} only
    // (card_id payloads throw 'Choose a Member').
    if ptype == "pick_same_name_member" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "member_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pick_baton_entered_member_heart: handler reads {slot} only and
    // validates it against candidate slots.
    if ptype == "pick_baton_entered_member_heart" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "slot").is_some()
                    && s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        if cands.is_empty() {
            cands = arr(prompt, "candidates")
                .iter()
                .filter(|c| s(c, "slot").is_some())
                .collect();
        }
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // play_wr_members_combined_cost: choose the best subset of WR
    // Members within max_count, max_combined_cost, and the empty
    // Stage slots. Generic sends the single strongest card_id,
    // which can exceed the combined-cost budget outright.
    if ptype == "play_wr_members_combined_cost" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let max_count = prompt
            .get("max_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("count").and_then(Value::as_i64))
            .or_else(|| prompt.get("max_pick").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(0) as usize;
        let max_combined = prompt
            .get("max_combined_cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_combined_cost").and_then(Value::as_i64))
            .unwrap_or(4)
            .max(0);
        let mut slots: Vec<String> = arr(prompt, "slots")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if slots.is_empty() {
            slots = ["left", "center", "right"]
                .iter()
                .filter(|slot| {
                    seat_player
                        .get("stage")
                        .and_then(|st| st.get(**slot))
                        .map_or(true, Value::is_null)
                })
                .map(|slot| slot.to_string())
                .collect();
        }
        let cap_count = max_count.min(slots.len());
        let group = s(&ab, "group").unwrap_or("").to_string();
        let cand_values: Vec<Value> = {
            let listed = arr(prompt, "candidates");
            if listed.is_empty() {
                collect_candidates(prompt)
            } else {
                listed.to_vec()
            }
        };
        // Contribution value with no cost penalty: playing from WR
        // is free except for the slot/budget it consumes.
        let value_of = |c: &Value| card_score(c) + i64_of(c, "cost").max(0);
        let mut items: Vec<(String, i64, i64)> = cand_values
            .iter()
            .filter(|c| {
                let type_ok = match s(c, "card_type_en") {
                    Some(t) => t == "Member",
                    None => match s(c, "card_type") {
                        Some(t) => t == "メンバー",
                        None => true,
                    },
                };
                type_ok
                    && (group.is_empty()
                        || s(c, "group") == Some(group.as_str())
                        || s(c, "subunit") == Some(group.as_str())
                        || c.get("subunits")
                            .and_then(Value::as_array)
                            .map_or(false, |a| a.iter().any(|v| v.as_str() == Some(group.as_str()))))
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .filter_map(|c| {
                s(c, "instance_id")
                    .map(|id| (id.to_string(), i64_of(c, "cost").max(0), value_of(c)))
            })
            .collect();
        items.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        // Small knapsack over (count, combined cost); slots cap the
        // count at 3, so the table stays tiny.
        let budget = max_combined as usize;
        let mut dp: Vec<Vec<Option<(i64, Vec<usize>)>>> =
            vec![vec![None; budget + 1]; cap_count + 1];
        dp[0][0] = Some((0, Vec::new()));
        for (idx, (_id, cost, value)) in items.iter().enumerate() {
            let cost = *cost as usize;
            if cost > budget {
                continue;
            }
            for count in (0..cap_count).rev() {
                for total in (0..=budget - cost).rev() {
                    let Some((base, chosen)) = dp[count][total].clone() else {
                        continue;
                    };
                    let cand = (base + *value, {
                        let mut v = chosen;
                        v.push(idx);
                        v
                    });
                    let slot = &mut dp[count + 1][total + cost];
                    if slot.as_ref().map_or(true, |(best, _)| cand.0 > *best) {
                        *slot = Some(cand);
                    }
                }
            }
        }
        let mut best: Option<(i64, Vec<usize>)> = None;
        for count in 0..=cap_count {
            for total in 0..=budget {
                if let Some((value, chosen)) = &dp[count][total] {
                    if best.as_ref().map_or(true, |(bv, _)| *value > *bv) {
                        best = Some((*value, chosen.clone()));
                    }
                }
            }
        }
        match best {
            Some((value, chosen)) if value > 0 && !chosen.is_empty() => {
                let ids: Vec<String> =
                    chosen.iter().map(|&i| items[i].0.clone()).collect();
                return Ok(json!({ "card_ids": ids }));
            }
            _ => return Ok(json!({ "choice": "skip" })),
        }
    }
    // play_stacked_member_from_under: combined confirm+pick in one
    // prompt — yes must carry {card_id, slot} (empty area). Generic
    // yes sends neither -> handler throws 'Choose 1 stacked Member'.
    if ptype == "play_stacked_member_from_under" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let slot = ["center", "left", "right"]
            .iter()
            .find(|pref| {
                arr(prompt, "empty_slots")
                    .iter()
                    .any(|v| v.as_str() == Some(pref))
            })
            .map(|s| s.to_string())
            .or_else(|| {
                arr(prompt, "empty_slots")
                    .first()
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        if let (Some(c0), Some(slot)) = (cands.first(), slot) {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "choice": "yes", "card_id": id, "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // replace_success_with_wr_live confirm: WR Live replaces source
    // Live in Success (source goes to WR) — accept only when a
    // group-matching WR Live outscores the source Live.
    if ptype == "replace_success_with_wr_live" && step == "confirm" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let group = s(&ab, "group").unwrap_or("μ's").to_string();
        let src_id = s(prompt, "source_id").unwrap_or("");
        let src_score = seat_player
            .get("live_zone")
            .and_then(Value::as_array)
            .and_then(|a| {
                a.iter()
                    .find(|c| s(c, "instance_id") == Some(src_id))
                    .map(|c| i64_of(c, "score"))
            })
            .unwrap_or(0);
        let gain = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map_or(false, |a| {
                a.iter().any(|c| {
                    (s(c, "card_type_en") == Some("Live")
                        || s(c, "card_type") == Some("ライブ"))
                        && (group.is_empty()
                            || s(c, "group") == Some(group.as_str())
                            || s(c, "subunit") == Some(group.as_str()))
                        && i64_of(c, "score") > src_score
                })
            });
        return Ok(json!({ "choice": if gain { "yes" } else { "no" } }));
    }
    // pick_wr_distinct_lives_opp_choice: offer pick_count WR Lives
    // with DISTINCT names; opponent then picks one for our hand, so
    // offer the weakest distinct names (strong lives stay in WR).
    if ptype == "pick_wr_distinct_lives_opp_choice" {
        let need = prompt
            .get("pick_count")
            .and_then(Value::as_i64)
            .unwrap_or(2)
            .max(0) as usize;
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "score"));
        let mut seen: Vec<String> = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        for c in cands {
            let label = s(c, "name_en").unwrap_or("").to_string();
            if !label.is_empty() && seen.contains(&label) {
                continue;
            }
            seen.push(label);
            if let Some(id) = s(c, "instance_id") {
                ids.push(id.to_string());
            }
            if ids.len() >= need {
                break;
            }
        }
        return Ok(json!({ "card_ids": ids }));
    }
    // opp_pick_wr_live_offer: we pick which offered Live goes to
    // the opponent's hand ({choice:"<instance_id>"}) — give weakest.
    if ptype == "opp_pick_wr_live_offer" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "score"));
        let pick = cands
            .first()
            .and_then(|c| s(c, "instance_id"))
            .map(str::to_string)
            .or_else(|| choices.first().cloned());
        if let Some(id) = pick {
            return Ok(json!({ "choice": id }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // sbp6_hand_deck_position: handler requires {discard_ids:[exactly 1]}
    // + position (s_bp6_effects.php:1118). Bury the weakest hand card.
    if ptype == "sbp6_hand_deck_position" {
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ranked: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        ranked.sort_by_key(|c| card_score(c));
        if let Some(c0) = ranked.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "discard_ids": [id], "choice": "bottom", "position": "bottom" }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // opp_pick_hidden_hand: prompt carries only hand_slots:{instance_id}
    // (no candidates/choices) — generic returns unmapped Err. Any slot
    // id is valid (handler PromptResolver.php:2031 reads {card_id}).
    if ptype == "opp_pick_hidden_hand" {
        for slot in arr(prompt, "hand_slots") {
            if let Some(id) = s(slot, "instance_id") {
                if Some(id) != failed_instance.as_deref() {
                    return Ok(json!({ "card_id": id }));
                }
            }
        }
        if let Some(c0) = arr(prompt, "hand_slots").first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_wait_group_member_draw_discard: pick_member step reads
    // singular {member_id} (PromptResolver.php:1245); shared wait branch
    // would send {member_ids}. Confirm step: accept iff a group member
    // is on stage (generic hand>3 rule declines winnable lines).
    if ptype == "optional_wait_group_member_draw_discard" {
        if step == "pick_member" {
            let hearts_of = |c: &Value| -> i64 {
                c.get("hearts")
                    .and_then(Value::as_array)
                    .map_or(0, |a| {
                        a.iter()
                            .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                            .sum()
                    })
            };
            let mut members: Vec<&Value> = arr(prompt, "stage_members")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            members.sort_by_key(|c| i64_of(c, "blade") + hearts_of(c));
            if let Some(m0) = members.first() {
                if let Some(id) = s(m0, "instance_id") {
                    return Ok(json!({ "member_id": id }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let group = s(&ab, "group")
            .or_else(|| s(prompt, "group"))
            .unwrap_or("")
            .to_string();
        let has_member = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    !cell.is_null()
                        && (group.is_empty()
                            || s(cell, "group") == Some(group.as_str())
                            || s(cell, "subunit") == Some(group.as_str()))
                })
            });
        return Ok(json!({ "choice": if has_member { "yes" } else { "no" } }));
    }
    // stack_energy_zone_pick: handler reads {energy_ids ?? card_ids}
    // with count >= need (nijigasaki_effects.php:1731); generic sends
    // singular {card_id} at need==1 -> throw. Always card_ids.
    if ptype == "stack_energy_zone_pick" {
        let need = prompt
            .get("energy_count")
            .and_then(Value::as_i64)
            .or_else(|| prompt.get("max_pick").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(1) as usize;
        let ids: Vec<String> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if !ids.is_empty() {
            return Ok(json!({ "card_ids": ids }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // stack_wr_under: handler reads {instance_ids} only
    // (pl_muse_pb2_effects.php:2059); generic card_ids silently stacks 0.
    if ptype == "stack_wr_under" {
        let need = prompt.get("count").and_then(Value::as_i64).unwrap_or(1).max(1) as usize;
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let ids: Vec<String> = cands
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "instance_ids": ids }));
    }
    // pb2_pick_unstack_toggle unstack step: {instance_ids} (handler
    // pl_muse_pb2_effects.php:2451); generic card_id unstacks nothing
    // and the toggle follow-up never opens. One strongest is enough.
    if ptype == "pb2_pick_unstack_toggle" && step == "unstack" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "instance_ids": [id] }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // reveal_hand_member_cost_live_score: handler reads {card_ids}
    // only and pays only when the revealed cost total hits a milestone
    // (PromptResolver.php:2712). Subset-sum to the highest achievable
    // milestone; empty reveal when none is achievable.
    if ptype == "reveal_hand_member_cost_live_score" {
        let milestones: Vec<i64> = arr(prompt, "milestones")
            .iter()
            .filter_map(Value::as_i64)
            .collect();
        let milestones = if milestones.is_empty() {
            vec![10, 20, 30, 40, 50]
        } else {
            milestones
        };
        let cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        // best[sum] = fewest-card subset (indices into cands)
        let mut best: std::collections::HashMap<i64, Vec<usize>> = Default::default();
        best.insert(0, Vec::new());
        for (i, c) in cands.iter().enumerate() {
            let cost = i64_of(c, "cost").max(0);
            let snapshot: Vec<(i64, Vec<usize>)> =
                best.iter().map(|(s, v)| (*s, v.clone())).collect();
            for (sum, chosen) in snapshot {
                let ns = sum + cost;
                let mut nv = chosen;
                nv.push(i);
                match best.get(&ns) {
                    Some(cur) if cur.len() <= nv.len() => {}
                    _ => {
                        best.insert(ns, nv);
                    }
                }
            }
        }
        let target = milestones
            .iter()
            .copied()
            .filter(|m| best.contains_key(m))
            .max();
        return Ok(match target {
            Some(m) => {
                let ids: Vec<String> = best[&m]
                    .iter()
                    .filter_map(|&i| s(cands[i], "instance_id").map(str::to_string))
                    .collect();
                json!({ "card_ids": ids })
            }
            None => json!({}),
        });
    }
    // sbp5_wr_lives_deck_top: iterative singular {card_id} until
    // max_pick or empty (s_bp5_effects.php:935); generic card_ids
    // finishes immediately with nothing deck-topped.
    if ptype == "sbp5_wr_lives_deck_top" {
        let max_pick = prompt
            .get("max_pick")
            .and_then(Value::as_i64)
            .unwrap_or(4)
            .max(0) as usize;
        let picked_ids: std::collections::HashSet<String> = arr(prompt, "picked")
            .iter()
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if picked_ids.len() >= max_pick {
            return Ok(json!({}));
        }
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| {
                    Some(id) != failed_instance.as_deref() && !picked_ids.contains(id)
                })
            })
            .collect();
        cands.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({}));
    }
    // pick_member_blade_bonus: handler reads {slots:[...]} (or {slot} /
    // choice), requires EXACTLY pick_count slots each ∈ candidate slots
    // (effects.php:3820-3844); generic sends card ids -> throw loop.
    // Grant the bonus to the strongest candidate members.
    if ptype == "pick_member_blade_bonus" {
        let need = prompt
            .get("pick_count")
            .and_then(Value::as_i64)
            .or_else(|| {
                prompt
                    .get("ability")
                    .and_then(|ab| ab.get("max_members"))
                    .and_then(Value::as_i64)
            })
            .or_else(|| prompt.get("max_members").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(1) as usize;
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "slot").map_or(false, |slot| !slot.is_empty())
                    && s(c, "instance_id")
                        .map_or(true, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let mut slots: Vec<String> = Vec::new();
        for c in cands {
            if slots.len() >= need {
                break;
            }
            if let Some(slot) = s(c, "slot") {
                if !slots.iter().any(|x| x == slot) {
                    slots.push(slot.to_string());
                }
            }
        }
        if slots.is_empty() {
            return Ok(json!({ "choice": "skip" }));
        }
        return Ok(json!({ "slots": slots }));
    }
    // reveal_hand_named_stack_under (μ's variant): yes/no confirm whose
    // handler ALSO reads {card_id} (pl_muse_gap_effects.php:1973); the
    // generic yes/no branch sends bare {choice:"yes"} -> throw loop.
    if ptype == "reveal_hand_named_stack_under"
        && choices.iter().any(|c| c == "yes")
    {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "choice": "yes", "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // discard_member_add_lower_wr_member: handler requires exactly 1
    // Member in discard_ids (nijigasaki_effects.php:1619); generic
    // yes/no sends no discard (no count keys on the ability). Discard
    // the highest-cost Member (widens the lower-cost WR pool most;
    // cheapest-value tiebreak among equal costs).
    if ptype == "discard_member_add_lower_wr_member" {
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let is_member = |c: &Value| {
            s(c, "card_type_en") == Some("Member") || s(c, "card_type") == Some("メンバー")
        };
        let mut members: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                is_member(c)
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        members.sort_by(|a, b| {
            i64_of(b, "cost")
                .cmp(&i64_of(a, "cost"))
                .then(card_score(a).cmp(&card_score(b)))
        });
        if let Some(m0) = members.first() {
            if let Some(id) = s(m0, "instance_id") {
                return Ok(json!({ "choice": "yes", "discard_ids": [id] }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // optional_discard_subunit_draw_buff_cost: exactly 1 discard that
    // must match the prompt subunit (hs_bp6_effects.php:1112); generic
    // yes/no discards the cheapest hand card unfiltered -> throw loop.
    if ptype == "optional_discard_subunit_draw_buff_cost" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let subunit = s(prompt, "subunit")
            .or_else(|| s(&ab, "discard_subunit"))
            .or_else(|| s(&ab, "subunit"))
            .unwrap_or("")
            .to_string();
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let matches = |c: &Value| {
            !subunit.is_empty()
                && (s(c, "group") == Some(subunit.as_str())
                    || s(c, "subunit") == Some(subunit.as_str())
                    || c.get("subunits")
                        .and_then(Value::as_array)
                        .map_or(false, |a| {
                            a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                        }))
        };
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                matches(c)
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        if let Some(c0) = pool.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "choice": "yes", "discard_ids": [id] }));
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // pb2_pick_distinct_discard_wait_opp discard step: handler requires
    // discard_ids with all-distinct card names (pl_muse_pb2_effects.php:
    // 2362); generic cheapest-N (or the full-hand sim) can duplicate a
    // name -> throw. Cheapest-first with name dedup over candidates.
    if ptype == "pb2_pick_distinct_discard_wait_opp" && step == "discard" {
        let need = prompt_pick_count(prompt, 1).max(1);
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| card_score(c));
        let mut seen_names: std::collections::HashSet<String> = Default::default();
        let mut ids: Vec<String> = Vec::new();
        for c in cands {
            if ids.len() >= need {
                break;
            }
            let name = s(c, "name_en")
                .or_else(|| s(c, "name"))
                .unwrap_or("")
                .to_string();
            if !name.is_empty() && !seen_names.insert(name) {
                continue;
            }
            if let Some(id) = s(c, "instance_id") {
                ids.push(id.to_string());
            }
        }
        if ids.is_empty() {
            return Ok(json!({ "choice": "skip" }));
        }
        return Ok(json!({ "discard_ids": ids }));
    }
    // optional_stage_reposition pick_dest step: handler reads {slot}
    // and throws when dest == from_slot (PromptResolver.php:3203,
    // effects.php:6581); generic re-sends the strongest candidate's
    // own slot. Send the first empty target slot (else first target).
    if ptype == "optional_stage_reposition" && step == "pick_dest" {
        let from = s(prompt, "from_slot").unwrap_or("").to_string();
        let targets: Vec<String> = arr(prompt, "target_slots")
            .iter()
            .filter_map(Value::as_str)
            .filter(|t| *t != from)
            .map(str::to_string)
            .collect();
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let pick = targets
            .iter()
            .find(|t| stage.get(t.as_str()).map_or(true, Value::is_null))
            .or_else(|| targets.first());
        if let Some(slot) = pick {
            return Ok(json!({ "slot": slot }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_pay_play_hand_member: yes/no confirm whose handler reads
    // {card_id} — empty silently skips the play (PromptResolver.php:
    // 1001). Generic bare yes never plays. Strongest affordable cand.
    if ptype == "optional_pay_play_hand_member" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cost = prompt
            .get("cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("cost").and_then(Value::as_i64))
            .unwrap_or(0);
        let active_energy = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
                    && i64_of(c, "cost") <= active_energy
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if active_energy >= cost {
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "choice": "yes", "card_id": id }));
                }
            }
        }
        return Ok(json!({ "choice": "no" }));
    }
    // optional_negate_member_live_start_add_wr: handler matches
    // {choice} against stage instance ids (PromptResolver.php:4628);
    // candidates are {slot, summary} wrappers that collect_candidates
    // drops, so generic sends {choice:"skip"} and the effect fizzles.
    // choices[1..] are the stage instance ids — take the first non-skip.
    if ptype == "optional_negate_member_live_start_add_wr" {
        for ch in &choices {
            if ch != "skip" && ch != "no" {
                return Ok(json!({ "choice": ch }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pb2_printemps_wait_members: handler reads {slots} and demands
    // EXACTLY max(2,pick_count??min??2) (pl_muse_pb2_effects.php:2896);
    // generic tail sent {card_ids,slot:first} -> count 1 -> throw loop.
    if ptype == "pb2_printemps_wait_members" {
        let need = prompt
            .get("pick_count")
            .and_then(Value::as_i64)
            .or_else(|| prompt.get("min").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(2) as usize;
        let mut slots: Vec<String> = Vec::new();
        for c in arr(prompt, "candidates") {
            if slots.len() >= need {
                break;
            }
            if let Some(slot) = s(c, "slot") {
                if !slot.is_empty() && !slots.iter().any(|x| x == slot) {
                    slots.push(slot.to_string());
                }
            }
        }
        if slots.is_empty() {
            return Ok(json!({ "choice": "skip" }));
        }
        return Ok(json!({ "slots": slots }));
    }
    // live_success_pay_choice_wr_add confirm: ungated creator; handler
    // throws "Need $cost active Energy" on yes when unaffordable
    // (hs_cl1_effects.php:296). Decline cleanly instead of looping.
    if ptype == "live_success_pay_choice_wr_add" && step == "confirm" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cost = ab.get("cost").and_then(Value::as_i64).unwrap_or(1);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        return Ok(json!({ "choice": if active >= cost { "yes" } else { "no" } }));
    }
    // optional_pay_energy_up_to: handler intval(choice) = amount paid
    // (PromptResolver.php:3826); generic string branch always sent
    // choices[0]="0" (silent zero). Pay the max affordable offered.
    if ptype == "optional_pay_energy_up_to" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cap = ab
            .get("max_cost")
            .and_then(Value::as_i64)
            .unwrap_or(2);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        let offered = choices
            .iter()
            .filter_map(|c| c.parse::<i64>().ok())
            .max()
            .unwrap_or(0);
        let pay = cap.min(offered).min(active).max(0);
        return Ok(json!({ "choice": pay.to_string() }));
    }
    // optional_discard_blade_per_card: up-to-max_discard discards pay
    // blade per card (PromptResolver.php:4161); generic never reads
    // max_discard -> bare yes, zero discards. Cheapest max_discard.
    if ptype == "optional_discard_blade_per_card" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let max_discard = prompt
            .get("max_discard")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_discard").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        let ids: Vec<String> = pool
            .iter()
            .take(max_discard)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if ids.is_empty() {
            return Ok(json!({ "choice": "no" }));
        }
        return Ok(json!({ "choice": "yes", "discard_ids": ids }));
    }
    // optional_discard_activate_wait_blade/hearts confirm: exactly 2
    // discards (ability.discard=2, handler nijigasaki_effects.php:1501);
    // generic hand>3 gate declines at hand==2,3. Accept iff a waited
    // member exists and hand can pay 2.
    if (ptype == "optional_discard_activate_wait_blade"
        || ptype == "optional_discard_activate_wait_hearts")
        && choices.iter().any(|c| c == "yes")
        && step != "pick_wait"
    {
        let has_waited = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && !cell
                            .get("active")
                            .and_then(Value::as_bool)
                            .unwrap_or(true)
                })
            });
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        let ids: Vec<String> = pool
            .iter()
            .take(2)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if has_waited && ids.len() == 2 {
            return Ok(json!({ "choice": "yes", "discard_ids": ids }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // batch99_stack_wr_member: handler reads pick_id ?? card_id and
    // slot (batch99_effects.php:456), falling back to source_slot host;
    // generic tail sent no slot -> always stacked under the source.
    // Send strongest WR pick + first occupied non-source stage target.
    if ptype == "batch99_stack_wr_member" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let src_slot = s(prompt, "source_slot").unwrap_or("").to_string();
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let targets: Vec<String> = arr(prompt, "stage_targets")
            .iter()
            .filter_map(|t| {
                t.as_str()
                    .map(str::to_string)
                    .or_else(|| s(t, "slot").map(str::to_string))
            })
            .collect();
        let occupied = |slot: &str| {
            stage
                .get(slot)
                .map_or(false, |c| !c.is_null())
        };
        let slot = targets
            .iter()
            .find(|t| **t != src_slot && occupied(t))
            .or_else(|| targets.iter().find(|t| occupied(t)))
            .or_else(|| targets.first())
            .cloned();
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                let mut data = json!({ "card_id": id });
                if let Some(slot) = slot {
                    data["slot"] = json!(slot);
                }
                return Ok(data);
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // discard_subunit_hand_draw: any-number discard_ids, draws n+1
    // (hs_pb1_effects.php:1175); generic sent exactly 1. Discard all
    // subunit candidates (max replacement draw).
    if ptype == "discard_subunit_hand_draw" {
        let ids: Vec<String> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "discard_ids": ids }));
    }
    // pb2_pick_opp_wait_activate pick step: handler slices {slots} to
    // prompt.max (default 3) and activates + draws per slot
    // (pl_muse_pb2_effects.php:2291); generic ignored `max` -> 1 only.
    if ptype == "pb2_pick_opp_wait_activate" && step == "pick" {
        let max = prompt.get("max").and_then(Value::as_i64).unwrap_or(3).max(1) as usize;
        let mut slots: Vec<String> = Vec::new();
        for c in arr(prompt, "candidates") {
            if slots.len() >= max {
                break;
            }
            if let Some(slot) = s(c, "slot") {
                if !slot.is_empty() && !slots.iter().any(|x| x == slot) {
                    slots.push(slot.to_string());
                }
            }
        }
        if slots.is_empty() {
            return Ok(json!({ "choice": "skip" }));
        }
        return Ok(json!({ "slots": slots }));
    }
    // sbp5_pay_energy_wr_subunit_blade: handler throws when WR has no
    // subunit-matching card (s_bp5_effects.php:866), after the energy
    // check; ungated creator. Yes only if affordable AND match exists.
    if ptype == "sbp5_pay_energy_wr_subunit_blade" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cost = ab.get("cost").and_then(Value::as_i64).unwrap_or(1);
        let subunit = s(&ab, "subunit").unwrap_or("Saint Snow").to_string();
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        let wr_match = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map_or(false, |wr| {
                wr.iter().any(|c| {
                    s(c, "group") == Some(subunit.as_str())
                        || s(c, "subunit") == Some(subunit.as_str())
                        || c.get("subunits")
                            .and_then(Value::as_array)
                            .map_or(false, |a| {
                                a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                            })
                })
            });
        return Ok(json!({ "choice": if active >= cost && wr_match { "yes" } else { "no" } }));
    }
    // optional_discard_add_cb_member_hs_live confirm: exact
    // prompt.discard ?? 2 discards on yes (hs_pb1_effects.php:1397);
    // generic hand>3 gate declines at hand<=3. Accept iff hand pays.
    if ptype == "optional_discard_add_cb_member_hs_live"
        && choices.iter().any(|c| c == "yes")
        && step != "pick_wr_member"
        && step != "pick_wr_live"
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = prompt
            .get("discard")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        let ids: Vec<String> = pool
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if ids.len() == need && need > 0 {
            return Ok(json!({ "choice": "yes", "discard_ids": ids }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // sbp5_discard_bladeless_wr_live discard step: up to max_discard
    // Members with EMPTY blade_hearts (s_bp5_effects.php:671); generic
    // tail was unmapped/unfiltered (no candidates on the prompt).
    if ptype == "sbp5_discard_bladeless_wr_live" && step == "discard" {
        let max_discard = prompt
            .get("max_discard")
            .and_then(Value::as_i64)
            .unwrap_or(2)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let bladeless = |c: &Value| {
            c.get("blade_hearts")
                .and_then(Value::as_array)
                .map_or(true, |a| a.is_empty())
        };
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                bladeless(c)
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        let ids: Vec<String> = pool
            .iter()
            .take(max_discard)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "discard_ids": ids }));
    }
    // (opponent_text_answer handled by the classifier-aware branch above.)
    // opp_blind_pick_hand_reveal: responder picks exactly pick_count
    // hand cards {card_ids} (pl_muse_gap_effects.php:2277); prompt
    // carries no candidates -> generic Err. Including a Live denies
    // the opponent's draw, so lead with the weakest Live, then cheapest.
    if ptype == "opp_blind_pick_hand_reveal" {
        let need = prompt.get("pick_count").and_then(Value::as_i64).unwrap_or(3).max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let is_live = |c: &Value| {
            s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
        };
        let mut lives: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                is_live(c)
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        lives.sort_by_key(|c| i64_of(c, "score"));
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        let mut ids: Vec<String> = Vec::new();
        if let Some(l0) = lives.first() {
            if let Some(id) = s(l0, "instance_id") {
                ids.push(id.to_string());
            }
        }
        for c in pool {
            if ids.len() >= need {
                break;
            }
            if let Some(id) = s(c, "instance_id") {
                if !ids.iter().any(|x| x == id) {
                    ids.push(id.to_string());
                }
            }
        }
        return Ok(json!({ "card_ids": ids }));
    }
    // sbp5_position_change_slot: {target_slot} from prompt.target_slots
    // (s_bp5_effects.php:963); generic Err-loop (target_slots not a
    // collect key) with energy already paid. Prefer an empty target.
    if ptype == "sbp5_position_change_slot" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let targets: Vec<String> = arr(prompt, "target_slots")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let pick = targets
            .iter()
            .find(|t| stage.get(t.as_str()).map_or(true, Value::is_null))
            .or_else(|| targets.first());
        if let Some(slot) = pick {
            return Ok(json!({ "target_slot": slot }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // (on_enter_draw_swap_area handled by the swap-area branch above,
    // which now also reads prompt.slots when choices is empty.)
    // score_if_stage_member_hearts: candidates are {slot, summary}
    // wrappers (dropped by collect_candidates -> generic Err); handler
    // reads {slot} only (PromptResolver.php:4186). Pick the slot whose
    // stage member meets min_hearts/min_blades (strongest otherwise).
    if ptype == "score_if_stage_member_hearts" {
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let check_blades = prompt
            .get("check_blades")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let threshold = if check_blades {
            prompt.get("min_blades").and_then(Value::as_i64).unwrap_or(0)
        } else {
            prompt.get("min_hearts").and_then(Value::as_i64).unwrap_or(6)
        };
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let mut scored: Vec<(bool, i64, String)> = Vec::new();
        for cand in arr(prompt, "candidates") {
            let Some(slot) = s(cand, "slot") else { continue };
            if slot.is_empty() {
                continue;
            }
            let m = stage.get(slot).cloned().unwrap_or(Value::Null);
            let val = if check_blades {
                i64_of(&m, "blade")
            } else {
                hearts_of(&m)
            };
            scored.push((val >= threshold, val, slot.to_string()));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        if let Some((_, _, slot)) = scored.first() {
            return Ok(json!({ "slot": slot }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_stack_energy{,_draw,_add_wr_live}: ungated creator;
    // yes throws when Energy Zone count < ability.energy
    // (nijigasaki_effects.php:1851). Decline cleanly when unaffordable.
    if matches!(
        ptype.as_str(),
        "optional_stack_energy" | "optional_stack_energy_draw" | "optional_stack_energy_add_wr_live"
    ) && choices.iter().any(|c| c == "yes")
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = ab.get("energy").and_then(Value::as_i64).unwrap_or(1).max(1);
        let zone_n = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| ez.len() as i64);
        return Ok(json!({ "choice": if zone_n >= need { "yes" } else { "no" } }));
    }
    // auto_subunit_enter_pay_activate_energy: cost lives at
    // ability.energy_cost (no prompt pay_cost) and the generic pay
    // gate substring-misses "pay_activate_energy" -> always-yes throw
    // loop (hs_pb1_effects.php:1108). Gate on active energy directly.
    if ptype == "auto_subunit_enter_pay_activate_energy" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cost = ab
            .get("energy_cost")
            .and_then(Value::as_i64)
            .or_else(|| prompt.get("energy_cost").and_then(Value::as_i64))
            .unwrap_or(1);
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        return Ok(json!({ "choice": if active >= cost { "yes" } else { "no" } }));
    }
    // optional_pos_change_subunit_blade: handler reads
    // {target_slot ?? slot} and throws when empty (hs_pb1_effects.php:
    // 1310); prompt carries only target_slots + yes/no choices, so the
    // generic yes/no bare-yes looped forever. Yes + first empty target.
    if ptype == "optional_pos_change_subunit_blade" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let targets: Vec<String> = arr(prompt, "target_slots")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let pick = targets
            .iter()
            .find(|t| stage.get(t.as_str()).map_or(true, Value::is_null))
            .or_else(|| targets.first());
        if let Some(slot) = pick {
            return Ok(json!({ "choice": "yes", "target_slot": slot }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // bp5_pick_kasumi_stage_hearts: handler reads {member_ids} and
    // demands exactly max_members (n_bp5_effects.php:1280); generic
    // tail sent {card_ids} (saved only at max=1 by card_id fallback).
    if ptype == "bp5_pick_kasumi_stage_hearts" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = prompt
            .get("max_members")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_members").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(1) as usize;
        let ids: Vec<String> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if ids.is_empty() {
            return Ok(json!({ "choice": "skip" }));
        }
        return Ok(json!({ "member_ids": ids }));
    }
    // pay_energy_reveal_live_wr_superset reveal step: handler pays
    // FIRST then requires a hand Live whose name matches a WR Live
    // (PromptResolver.php:5000); revealing a non-matching Live pays
    // for nothing. Reveal the matching-name Live (strongest match),
    // else the weakest Live (cheapest information).
    if ptype == "pay_energy_reveal_live_wr_superset" && step == "reveal_hand_live" {
        let wr_names: Vec<String> = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|c| {
                s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
            })
            .filter_map(|c| {
                s(c, "name_en")
                    .or_else(|| s(c, "name"))
                    .map(str::to_string)
            })
            .collect();
        let mut matches: Vec<&Value> = Vec::new();
        let mut rest: Vec<&Value> = Vec::new();
        for c in arr(prompt, "candidates") {
            let Some(id) = s(c, "instance_id") else { continue };
            if Some(id) == failed_instance.as_deref() {
                continue;
            }
            let nm = s(c, "name_en").or_else(|| s(c, "name")).unwrap_or("");
            let hit = wr_names.iter().any(|w| {
                !nm.is_empty()
                    && (w.to_lowercase().contains(&nm.to_lowercase())
                        || nm.to_lowercase().contains(&w.to_lowercase()))
            });
            if hit {
                matches.push(c);
            } else {
                rest.push(c);
            }
        }
        let pool = if matches.is_empty() { &rest } else { &matches };
        let mut pool: Vec<&Value> = pool.iter().copied().collect();
        if matches.is_empty() {
            pool.sort_by_key(|c| i64_of(c, "score"));
        } else {
            pool.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
        }
        if let Some(c0) = pool.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // live_start_arise_choice: generic always sent first choice
    // "activate", which silently fizzles with no waited own member
    // (pl_muse_gap_effects.php:2199). Activate only if one waits;
    // else wait-mode (opponent member) does real work.
    if ptype == "live_start_arise_choice" && choices.iter().any(|c| c == "activate") {
        let own_waited = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && !cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                })
            });
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let opp_has_member = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("stage"))
            .and_then(Value::as_object)
            .map_or(false, |stage| stage.values().any(|c| c.is_object()));
        let choice = if own_waited {
            "activate"
        } else if opp_has_member && choices.iter().any(|c| c == "wait") {
            "wait"
        } else {
            "activate"
        };
        return Ok(json!({ "choice": choice }));
    }
    // buff_member_matching_discarded_group: handler reads {slot}
    // (PromptResolver.php:5072); "discard" substring hijacked the
    // generic tail into {discard_ids} (rescued once, wrong target).
    // Buff the strongest same-group candidate's slot in one shot.
    if ptype == "buff_member_matching_discarded_group" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty()))
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // bp7 grant_blade_members (bp7_pick_cards): handler reads {slots}
    // first, capped at dynamic pick_max (bp7_effects.php:3576); generic
    // sent 1 card_id -> Blade to 1 member instead of up to N.
    if ptype == "bp7_pick_cards" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        if s(&ab, "type") == Some("grant_blade_members") {
            let max = prompt
                .get("pick_max")
                .and_then(Value::as_i64)
                .or_else(|| ab.get("pick_max").and_then(Value::as_i64))
                .unwrap_or(3)
                .max(1) as usize;
            let mut slots: Vec<String> = Vec::new();
            for c in arr(prompt, "candidates") {
                if slots.len() >= max {
                    break;
                }
                if let Some(slot) = s(c, "slot") {
                    if !slot.is_empty() && !slots.iter().any(|x| x == slot) {
                        slots.push(slot.to_string());
                    }
                }
            }
            if !slots.is_empty() {
                return Ok(json!({ "slots": slots }));
            }
        }
    }
    // optional_discard_blade_draw_if_live: discarding a Live fires the
    // draw (PromptResolver.php:2758); generic cheapest discard usually
    // missed it. Prefer the weakest Live, fill with cheapest.
    if ptype == "optional_discard_blade_draw_if_live" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = prompt
            .get("discard")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(1)
            .max(1) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let is_live = |c: &Value| {
            s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
        };
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by(|a, b| {
            b_is_live_key(is_live(b))
                .cmp(&b_is_live_key(is_live(a)))
                .then(card_score(a).cmp(&card_score(b)))
        });
        fn b_is_live_key(b: bool) -> u8 {
            if b { 1 } else { 0 }
        }
        let ids: Vec<String> = pool
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        if ids.len() == need {
            return Ok(json!({ "choice": "yes", "discard_ids": ids }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // bp5_wait_discard_look_reveal confirm step: yes waits self then
    // opens the exact discard step (n_bp5_effects.php:1146); generic
    // hand>3 gate declined at hand<=3 (need lives on the discard step).
    if ptype == "bp5_wait_discard_look_reveal" && step == "confirm" {
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0, |a| a.len());
        return Ok(json!({ "choice": if hand_n >= 1 { "yes" } else { "no" } }));
    }
    // optional_stack_energy_draw_blade_all: sibling gate missed —
    // handler grants draw+blade-all on yes regardless of Energy Zone
    // count (nijigasaki_effects.php:1816); decline when unfunded.
    if ptype == "optional_stack_energy_draw_blade_all"
        && choices.iter().any(|c| c == "yes")
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = ab.get("energy").and_then(Value::as_i64).unwrap_or(1).max(1);
        let zone_n = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| ez.len() as i64);
        return Ok(json!({ "choice": if zone_n >= need { "yes" } else { "no" } }));
    }
    // sbp5_aqours_blade_or_position: generic always sent first choice
    // "blade", which silently finishes with no other group member
    // (s_bp5_effects.php:710). Position when no other group member.
    if ptype == "sbp5_aqours_blade_or_position"
        && choices.iter().any(|c| c == "blade")
        && choices.iter().any(|c| c == "position")
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let group = s(&ab, "group").unwrap_or("Sunshine").to_string();
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let has_other = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && s(cell, "instance_id") != Some(src_id.as_str())
                        && s(cell, "group") == Some(group.as_str())
                })
            });
        return Ok(json!({ "choice": if has_other { "blade" } else { "position" } }));
    }
    // choice_energy_or_wr_lives_deck_top: generic always "energy";
    // wasted when all Energy already active (nijigasaki_effects.php:
    // 2032). Lives-to-deck-top then.
    if ptype == "choice_energy_or_wr_lives_deck_top"
        && choices.iter().any(|c| c == "energy")
        && choices.iter().any(|c| c == "lives")
    {
        let (active, total) = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or((0i64, 0i64), |ez| {
                (
                    ez.iter()
                        .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                        .count() as i64,
                    ez.len() as i64,
                )
            });
        let pick = if total > 0 && active >= total { "lives" } else { "energy" };
        return Ok(json!({ "choice": pick }));
    }
    // bp5_wr_live_distinct_choice: generic always first choice
    // ("by_name", 1 Live); "by_group" yields 2 Lives when legal.
    if ptype == "bp5_wr_live_distinct_choice" && choices.iter().any(|c| c == "by_group") {
        return Ok(json!({ "choice": "by_group" }));
    }
    // optional_leave_mus_score_add_wr_live pick_member: handler accepts
    // {card_id} (pl_muse_gap_effects.php:2347); generic strongest sent
    // the best μ's member to WR — sacrifice the weakest instead.
    if ptype == "optional_leave_mus_score_add_wr_live" && step == "pick_member" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| card_score(c));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // bp7_choose_player: burying the opponent's WR members beats
    // burying your own (bp7_effects.php:4200); generic always sent
    // first choice "self".
    if matches!(ptype.as_str(), "bp7_choose_player" | "choose_player_wr_bottom")
        && choices.iter().any(|c| c == "opponent")
    {
        return Ok(json!({ "choice": "opponent" }));
    }
    // opp_member_match_heart_blade: gains per shared heart color /
    // equal cost / equal blade vs the source member
    // (nijigasaki_effects.php:1985); generic strongest pick often
    // matched nothing (+0 silently). Maximize matches, honor
    // ability.exclude_names, send {card_id, slot}.
    if ptype == "opp_member_match_heart_blade" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let exclude: Vec<String> = ab
            .get("exclude_names")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let src = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .and_then(|stage| {
                stage
                    .values()
                    .find(|cell| s(cell, "instance_id") == Some(src_id.as_str()))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let src_colors: Vec<String> = src
            .get("hearts")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|h| s(h, "color").map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let mut best: Option<(i64, i64, String, String)> = None;
        for cand in arr(prompt, "candidates") {
            let Some(id) = s(cand, "instance_id") else { continue };
            if Some(id) == failed_instance.as_deref() {
                continue;
            }
            let nm = s(cand, "name_en").or_else(|| s(cand, "name")).unwrap_or("");
            if exclude.iter().any(|x| x == nm) {
                continue;
            }
            let share = if src_colors.is_empty() {
                0
            } else {
                cand.get("hearts")
                    .and_then(Value::as_array)
                    .map_or(0, |a| {
                        a.iter()
                            .filter(|h| {
                                s(h, "color")
                                    .map_or(false, |c| src_colors.iter().any(|x| x == c))
                            })
                            .count() as i64
                    })
            };
            let score = (if share > 0 { 1 } else { 0 })
                + if i64_of(cand, "cost") == i64_of(&src, "cost") && !src.is_null() { 1 } else { 0 }
                + if i64_of(cand, "blade") == i64_of(&src, "blade") && !src.is_null() { 1 } else { 0 };
            let slot = s(cand, "slot").unwrap_or("").to_string();
            let entry = (score, card_score(cand), id.to_string(), slot);
            if best.as_ref().map_or(true, |b| entry.0 > b.0 || (entry.0 == b.0 && entry.1 > b.1)) {
                best = Some(entry);
            }
        }
        if let Some((_, _, id, slot)) = best {
            let mut data = json!({ "card_id": id });
            if !slot.is_empty() {
                data["slot"] = json!(slot);
            }
            return Ok(data);
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // bp5_discard_pay_wr_live_score pick_live step: handler reads
    // {card_id ?? wr_live_id} (n_bp5_effects.php:999); the "discard"
    // substring hijacked every step into {discard_ids} -> throw loop.
    // Pay = candidate Live's score; pick the strongest affordable,
    // else skip (handler skip path exists at pick_live).
    if ptype == "bp5_discard_pay_wr_live_score" && step == "pick_live" {
        let active = seat_player
            .get("energy_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |ez| {
                ez.iter()
                    .filter(|e| e.get("active").and_then(Value::as_bool).unwrap_or(false))
                    .count() as i64
            });
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
                    && i64_of(c, "score") <= active
            })
            .collect();
        cands.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // activated_discard_trigger_on_enter: handler reads
    // {card_id ?? hand_card_id ?? choice} (sp_bp2_effects.php:1074);
    // "discard" substring sent whole-hand {discard_ids} -> throw loop.
    // Send the strongest eligible candidate as {card_id}.
    if ptype == "activated_discard_trigger_on_enter" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pb2_printemps_cost_mode: bare {choice:"discard2"} with hand<2
    // loops forever (handler reopens exact-2 discard; wait2 never
    // tried). Choose wait2 when discard2 is unaffordable and two
    // other active Printemps exist; else discard2.
    if ptype == "pb2_printemps_cost_mode" {
        let subunit = s(prompt, "subunit").unwrap_or("Printemps").to_string();
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        let other_active = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(0i64, |stage| {
                stage
                    .values()
                    .filter(|cell| {
                        cell.is_object()
                            && s(cell, "instance_id") != Some(src_id.as_str())
                            && cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                            && (s(cell, "subunit") == Some(subunit.as_str())
                                || s(cell, "group") == Some(subunit.as_str())
                                || cell
                                    .get("subunits")
                                    .and_then(Value::as_array)
                                    .map_or(false, |a| {
                                        a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                                    }))
                    })
                    .count() as i64
            });
        let choice = if hand_n >= 2 {
            "discard2"
        } else if other_active >= 2 {
            "wait2"
        } else {
            "discard2"
        };
        return Ok(json!({ "choice": choice }));
    }
    // shuffle_named_from_waiting_pick: handler reads {card_ids} ONLY
    // (PromptResolver.php:2237); at need==1 the generic tail sent
    // {card_id} -> throw loop. Always send card_ids (strongest N).
    if ptype == "shuffle_named_from_waiting_pick" {
        let need = prompt_pick_count(prompt, 1).max(1);
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let ids: Vec<String> = cands
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "card_ids": ids }));
    }
    // optional_wait_self_look_reveal: ungated creator re hand size.
    // Confirm: yes only when hand can pay discard_count (else the
    // handler reopens an unfillable discard step -> Err loop).
    // Discard step: exact discard_ids (generic tail sent card_id).
    if ptype == "optional_wait_self_look_reveal" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("discard").and_then(Value::as_i64))
            .unwrap_or(0)
            .max(0) as usize;
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut pool: Vec<&Value> = hand
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        pool.sort_by_key(|c| card_score(c));
        if step == "discard" {
            let ids: Vec<String> = pool
                .iter()
                .take(need)
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
            return Ok(json!({ "discard_ids": ids }));
        }
        if hand.len() >= need {
            if need == 0 {
                return Ok(json!({ "choice": "yes" }));
            }
            let ids: Vec<String> = pool
                .iter()
                .take(need)
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
            return Ok(json!({ "choice": "yes", "discard_ids": ids }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // optional_wr_members_deck_bottom_milestones pick_members step:
    // reward only when combined cost hits a milestone key
    // (nijigasaki_effects.php:2134); generic strongest-N buried cards
    // for nothing. Subset-sum to the highest reachable milestone;
    // empty send declines cleanly when none is reachable.
    if ptype == "optional_wr_members_deck_bottom_milestones" && step == "pick_members" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let milestones: Vec<i64> = prompt
            .get("milestones")
            .or_else(|| ab.get("milestones"))
            .and_then(Value::as_object)
            .map(|o| {
                o.keys()
                    .filter_map(|k| k.parse::<i64>().ok())
                    .collect()
            })
            .unwrap_or_default();
        let max_pick = prompt
            .get("max_pick")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_pick").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(0) as usize;
        let cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        // best[sum] = fewest-card subset (indices into cands), size<=max_pick
        let mut best: std::collections::HashMap<i64, Vec<usize>> = Default::default();
        best.insert(0, Vec::new());
        for (i, c) in cands.iter().enumerate() {
            let cost = i64_of(c, "cost").max(0);
            let snapshot: Vec<(i64, Vec<usize>)> =
                best.iter().map(|(s, v)| (*s, v.clone())).collect();
            for (sum, chosen) in snapshot {
                if chosen.len() >= max_pick {
                    continue;
                }
                let ns = sum + cost;
                let mut nv = chosen;
                nv.push(i);
                match best.get(&ns) {
                    Some(cur) if cur.len() <= nv.len() => {}
                    _ => {
                        best.insert(ns, nv);
                    }
                }
            }
        }
        let target = milestones
            .iter()
            .copied()
            .filter(|m| best.contains_key(m))
            .max();
        return Ok(match target {
            Some(m) => {
                let ids: Vec<String> = best[&m]
                    .iter()
                    .filter_map(|&i| s(cands[i], "instance_id").map(str::to_string))
                    .collect();
                json!({ "card_ids": ids })
            }
            None => json!({ "card_ids": [] }),
        });
    }
    // maki_reveal5_choose_color: ALL top-5 revealed must match the
    // chosen color (pl_muse_gap_effects.php:1494); generic heart
    // branch picked the LEAST-supplied color (anti-optimal). Pick
    // the most heart-prevalent offered color across hand+stage+WR.
    if ptype == "maki_reveal5_choose_color" {
        let mut totals: std::collections::HashMap<String, i64> =
            Default::default();
        let add_hearts = |c: &Value, totals: &mut std::collections::HashMap<String, i64>| {
            if let Some(a) = c.get("hearts").and_then(Value::as_array) {
                for h in a {
                    if let Some(col) = s(h, "color") {
                        *totals.entry(col.to_string()).or_insert(0) +=
                            h.get("count").and_then(Value::as_i64).unwrap_or(0);
                    }
                }
            }
        };
        for zone in ["hand", "waiting_room"] {
            if let Some(a) = seat_player.get(zone).and_then(Value::as_array) {
                for c in a {
                    add_hearts(c, &mut totals);
                }
            }
        }
        if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
            for cell in stage.values() {
                add_hearts(cell, &mut totals);
            }
        }
        let mut best: Option<(i64, String)> = None;
        for ch in &choices {
            let n = totals.get(ch).copied().unwrap_or(0);
            if best.as_ref().map_or(true, |(bn, _)| n > *bn) {
                best = Some((n, ch.clone()));
            }
        }
        if let Some((_, ch)) = best {
            return Ok(json!({ "choice": ch }));
        }
        return Ok(json!({ "choice": choices.first().cloned().unwrap_or_else(|| "skip".to_string()) }));
    }
    // pb2_pick_toggle_printemps: toggle loop reopens with ALL subunit
    // members as candidates; stateless strongest-pick re-toggled the
    // same member (net zero). Prefer a currently-Waited candidate
    // (after toggling it Active, the next call picks the next waited
    // one); else the weakest active candidate.
    if ptype == "pb2_pick_toggle_printemps" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let mut waited_pick: Option<String> = None;
        let mut active_pick: Option<(i64, String)> = None;
        for cand in arr(prompt, "candidates") {
            let Some(slot) = s(cand, "slot") else { continue };
            if slot.is_empty() {
                continue;
            }
            let cell = stage.get(slot).cloned().unwrap_or(Value::Null);
            let is_wait = !cell
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if is_wait && waited_pick.is_none() {
                waited_pick = Some(slot.to_string());
            } else if !is_wait {
                let sc = card_score(&cell);
                if active_pick.as_ref().map_or(true, |(bs, _)| sc < *bs) {
                    active_pick = Some((sc, slot.to_string()));
                }
            }
        }
        if let Some(slot) = waited_pick.or_else(|| active_pick.map(|(_, s)| s)) {
            return Ok(json!({ "slot": slot }));
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // player_choice_wr_members_deck_bottom: pick_player must WING an
    // opponent with WR Members (handler throws on empty target WR,
    // nijigasaki_effects.php:2196); generic always sent "self".
    // pick_members: bury the WEAKEST max_pick candidates.
    if ptype == "player_choice_wr_members_deck_bottom" {
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let wr_members = |pl: &Value| -> usize {
            pl.get("waiting_room")
                .and_then(Value::as_array)
                .map_or(0, |wr| {
                    wr.iter()
                        .filter(|c| {
                            s(c, "card_type_en") == Some("Member")
                                || s(c, "card_type") == Some("メンバー")
                        })
                        .count()
                })
        };
        if step == "pick_members" {
            let max_pick = prompt_pick_count(prompt, 2).max(1);
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by_key(|c| card_score(c));
            let ids: Vec<String> = cands
                .iter()
                .take(max_pick)
                .filter_map(|c| s(c, "instance_id").map(str::to_string))
                .collect();
            return Ok(json!({ "card_ids": ids }));
        }
        let opp_pl = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .cloned()
            .unwrap_or(Value::Null);
        let choice = if wr_members(&opp_pl) > 0 {
            "opp"
        } else {
            "self"
        };
        return Ok(json!({ "choice": choice }));
    }
    // optional_shuffle_wr_members_deck_bottom: yes shuffles ALL WR
    // Members to deck bottom for a blade reward that needs
    // min_subunit (default 15) matching members (hs_bp6_effects.php:
    // 1218); below that it is pure loss. Decline when short.
    if ptype == "optional_shuffle_wr_members_deck_bottom" {
        let subunit = s(prompt, "subunit").unwrap_or("").to_string();
        let min_sub = prompt
            .get("min_subunit")
            .and_then(Value::as_i64)
            .unwrap_or(15)
            .max(0);
        let matches = |c: &Value| {
            !subunit.is_empty()
                && (s(c, "subunit") == Some(subunit.as_str())
                    || s(c, "group") == Some(subunit.as_str())
                    || c.get("subunits")
                        .and_then(Value::as_array)
                        .map_or(false, |a| {
                            a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                        }))
        };
        let n_match = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map_or(0i64, |wr| wr.iter().filter(|c| matches(c)).count() as i64);
        return Ok(json!({ "choice": if n_match >= min_sub { "yes" } else { "no" } }));
    }
    // bp7_confirm discard_hand_all_draw: always-yes dumped the whole
    // hand sight-unseen (bp7_effects.php:4305). Decline when the hand
    // is bigger than the draw (replacing up loses cards).
    if ptype == "bp7_confirm" && s(prompt, "bp7_action") == Some("discard_hand_all_draw") {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let draw = ab.get("draw").and_then(Value::as_i64).unwrap_or(6);
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        return Ok(json!({ "choice": if hand_n <= draw { "yes" } else { "no" } }));
    }
    // live_success_optional_mill_if_subunit: blind-mills own deck top
    // (hs_pb1_effects.php:1450). Decline when the deck is thin.
    if ptype == "live_success_optional_mill_if_subunit" {
        let deck_n = seat_player
            .get("main_deck")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        return Ok(json!({ "choice": if deck_n >= 20 { "yes" } else { "no" } }));
    }
    // optional_wait_self_center_blade: yes waits self FIRST, then the
    // center bonus only if Center is in ability.group (default μ's)
    // (PromptResolver.php:3127, effects.php:3854). Decline when the
    // bonus cannot land.
    if ptype == "optional_wait_self_center_blade" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let group = s(&ab, "group").unwrap_or("μ's").to_string();
        let center = seat_player
            .get("stage")
            .and_then(|s| s.get("center"))
            .cloned()
            .unwrap_or(Value::Null);
        let ok = center.is_object()
            && (s(&center, "group") == Some(group.as_str())
                || s(&center, "subunit") == Some(group.as_str())
                || center
                    .get("subunits")
                    .and_then(Value::as_array)
                    .map_or(false, |a| {
                        a.iter().any(|x| x.as_str() == Some(group.as_str()))
                    }));
        return Ok(json!({ "choice": if ok { "yes" } else { "no" } }));
    }
    // choose_required_heart_pair_gray: sets required hearts to
    // 2x(choice)+1 gray (PromptResolver.php:3377) — scoreable only if
    // the stage already supplies 2 of that color. Generic missed this
    // type (no choose_heart prefix) and picked least-supplied (the
    // unfillable one). Pick the MOST-supplied offered color.
    // choose_replace_member_hearts shares the most-supplied logic
    // (member's printed hearts become [choice]).
    if ptype == "choose_required_heart_pair_gray" || ptype == "choose_replace_member_hearts" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let colors: Vec<String> = ab
            .get("colors")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_else(|| vec!["pink".into(), "green".into(), "blue".into()]);
        let mut supply: std::collections::HashMap<String, i64> = Default::default();
        if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
            for cell in stage.values() {
                if let Some(a) = cell.get("hearts").and_then(Value::as_array) {
                    for h in a {
                        if let Some(col) = s(h, "color") {
                            *supply.entry(col.to_string()).or_insert(0) +=
                                h.get("count").and_then(Value::as_i64).unwrap_or(0);
                        }
                    }
                }
            }
        }
        let mut best: Option<(i64, String)> = None;
        for col in &colors {
            let d = supply.get(col).copied().unwrap_or(0);
            if best.as_ref().map_or(true, |(bd, _)| d > *bd) {
                best = Some((d, col.clone()));
            }
        }
        if let Some((_, col)) = best {
            return Ok(json!({ "choice": col }));
        }
        return Ok(json!({ "choice": choices.first().cloned().unwrap_or_else(|| "skip".to_string()) }));
    }
    // opp_pick_stage_active: the RESPONDER is the victim — sacrifice
    // the WEAKEST own active member (handler PromptResolver.php:2010;
    // generic strongest tail maximized the loss).
    if ptype == "opp_pick_stage_active" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let mut cands: Vec<&Value> = arr(prompt, "stage_members")
            .iter()
            .filter(|c| s(c, "instance_id").is_some())
            .collect();
        if cands.is_empty() {
            cands = arr(prompt, "candidates").iter().collect::<Vec<&Value>>();
        }
        let mut scored: Vec<(i64, String, String)> = Vec::new();
        for c in &cands {
            let Some(id) = s(c, "instance_id") else { continue };
            if Some(id) == failed_instance.as_deref() {
                continue;
            }
            let slot = s(c, "slot").unwrap_or("").to_string();
            let cell = stage.get(slot.as_str()).cloned().unwrap_or(Value::Null);
            let active = c
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| {
                    cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                });
            if active {
                scored.push((card_score(c), id.to_string(), slot));
            }
        }
        scored.sort();
        if let Some((_, id, slot)) = scored.first() {
            let mut data = json!({ "member_id": id });
            if !slot.is_empty() {
                data["slot"] = json!(slot);
            }
            return Ok(data);
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_reveal_live_deck_bottom_surveil pick_hand_live: bury
    // the WEAKEST hand Live (handler PromptResolver.php:4806; generic
    // buried the strongest).
    if ptype == "optional_reveal_live_deck_bottom_surveil" && step == "pick_hand_live" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "score"));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_success_wr_live_swap: confirm only when a matching WR
    // Live exists (else Success is sacrificed for nothing,
    // PromptResolver.php:3478); pick_success_live weakest (CPU asc).
    if ptype == "optional_success_wr_live_swap" {
        let group = s(prompt, "group").unwrap_or("Nijigasaki").to_string();
        let in_group = |c: &Value| {
            s(c, "group") == Some(group.as_str())
                || s(c, "subunit") == Some(group.as_str())
                || c.get("subunits")
                    .and_then(Value::as_array)
                    .map_or(false, |a| {
                        a.iter().any(|x| x.as_str() == Some(group.as_str()))
                    })
        };
        if step == "confirm" {
            let wr_live = seat_player
                .get("waiting_room")
                .and_then(Value::as_array)
                .map_or(false, |wr| {
                    wr.iter().any(|c| {
                        in_group(c)
                            && (s(c, "card_type_en") == Some("Live")
                                || s(c, "card_type") == Some("ライブ"))
                    })
                });
            return Ok(json!({ "choice": if wr_live { "yes" } else { "no" } }));
        }
        if step == "pick_success_live" {
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by_key(|c| i64_of(c, "score"));
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
    }
    // optional_wr_member_reenter: picking a member sends it to WR and
    // re-enters the first same-name WR copy (or itself, refiring
    // on-enter) (PromptResolver.php:2987). Confirm only when a WR copy
    // exists; pick the weakest qualifying slot.
    if ptype == "optional_wr_member_reenter" {
        let wr_names: Vec<String> = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map(|wr| {
                wr.iter()
                    .filter_map(|c| s(c, "name_en").or_else(|| s(c, "name")).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let name_of = |c: &Value| {
            s(c, "name_en")
                .or_else(|| s(c, "name"))
                .unwrap_or("")
                .to_string()
        };
        let qualifying = |c: &Value| -> bool {
            let n = name_of(c);
            !n.is_empty() && wr_names.iter().any(|w| w == &n)
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty()))
            .collect();
        cands.sort_by_key(|c| card_score(c));
        let pick = cands
            .iter()
            .find(|c| qualifying(c))
            .or_else(|| cands.first());
        if step == "pick_stage" {
            if let Some(c0) = pick {
                if let Some(slot) = s(c0, "slot") {
                    return Ok(json!({ "slot": slot }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
        let has_qualifying = cands.iter().any(|c| qualifying(c));
        if has_qualifying {
            if let Some(c0) = pick {
                if let Some(slot) = s(c0, "slot") {
                    return Ok(json!({ "choice": "yes", "slot": slot }));
                }
            }
            return Ok(json!({ "choice": "yes" }));
        }
        return Ok(json!({ "choice": "no" }));
    }
    // optional_wr_members_deck_bottom_hearts_blade: exactly exact_pick
    // WR Members buried; blade only if their heart total >= min_hearts
    // (PromptResolver.php:395). Confirm only when reachable; pick the
    // exact subset with maximum hearts.
    if ptype == "optional_wr_members_deck_bottom_hearts_blade" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let exact = prompt
            .get("exact_pick")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("exact_pick").and_then(Value::as_i64))
            .unwrap_or(2)
            .max(1) as usize;
        let min_hearts = prompt
            .get("min_hearts")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("min_hearts").and_then(Value::as_i64))
            .unwrap_or(0);
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            hearts_of(b)
                .cmp(&hearts_of(a))
                .then(card_score(a).cmp(&card_score(b)))
        });
        let top: Vec<&Value> = cands.iter().copied().take(exact).collect();
        let total: i64 = top.iter().map(|c| hearts_of(c)).sum();
        if step != "pick_members" {
            let reachable = top.len() == exact && total >= min_hearts;
            return Ok(json!({ "choice": if reachable { "yes" } else { "no" } }));
        }
        let ids: Vec<String> = top
            .iter()
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "card_ids": ids }));
    }
    // live_start_activate_stage_live_start_ability: only the FIRST
    // live_start/on_enter_or_live_start ability fires; candidates are
    // not filtered for having one (hs_pb1_effects.php:1484). Pick a
    // slot whose stage member actually has one; skip when none do.
    if ptype == "live_start_activate_stage_live_start_ability" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let has_ls = |slot: &str| -> bool {
            stage
                .get(slot)
                .and_then(|m| m.get("abilities"))
                .and_then(Value::as_array)
                .map_or(false, |abs| {
                    abs.iter().any(|a| {
                        matches!(
                            s(a, "trigger"),
                            Some("live_start") | Some("on_enter_or_live_start")
                        )
                    })
                })
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty() && has_ls(sl)))
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // player_choice_wr_live_deck_bottom_draw: bury the OPPONENT's
    // strongest WR Live (+draw for us); generic always sent "self"
    // first choice and buried our strongest (PromptResolver.php:4913).
    if ptype == "player_choice_wr_live_deck_bottom_draw" {
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        if step == "pick_wr_live" {
            let target = s(prompt, "target").unwrap_or("").to_string();
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            if target == opp_pid {
                cands.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
            } else {
                cands.sort_by_key(|c| i64_of(c, "score"));
            }
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
        let opp_has_live = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("waiting_room"))
            .and_then(Value::as_array)
            .map_or(false, |wr| {
                wr.iter().any(|c| {
                    s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
                })
            });
        return Ok(json!({ "choice": if opp_has_live { "opponent" } else { "self" } }));
    }
    // live_start_center_cost_choice pick_mode: wait_opp is never
    // chosen by first-choice generic; take it when a legal opponent
    // target exists (cost <= ability.wait_opp_max_cost).
    if ptype == "live_start_center_cost_choice"
        && choices.iter().any(|c| c == "wait_opp")
        && step != "pick_stage_blade"
        && step != "pick_opp_wait"
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let max_cost = ab
            .get("wait_opp_max_cost")
            .and_then(Value::as_i64)
            .unwrap_or(i64::MAX);
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let has_target = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("stage"))
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object() && i64_of(cell, "cost") <= max_cost
                })
            });
        return Ok(json!({ "choice": if has_target { "wait_opp" } else { "blade" } }));
    }
    // mill_fill_wr_optional_live_deck_top: surfacing a milled Live to
    // deck top blindly (own deck order is never peeked — fairness);
    // skip when every milled Live is worthless (score <= 2).
    if ptype == "mill_fill_wr_optional_live_deck_top" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| i64_of(b, "score").cmp(&i64_of(a, "score")));
        if let Some(c0) = cands.first() {
            if i64_of(c0, "score") <= 2 {
                return Ok(json!({ "choice": "skip" }));
            }
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_position_change_all_muse: unconditional left<->center
    // swap (PromptResolver.php:3228). Only swap when it upgrades
    // Center (weak occupant moves left).
    if ptype == "optional_position_change_all_muse" {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let left = stage.get("left").cloned().unwrap_or(Value::Null);
        let center = stage.get("center").cloned().unwrap_or(Value::Null);
        let yes = left.is_object()
            && center.is_object()
            && card_score(&left) < card_score(&center);
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // waive_required_heart_color: waive 1 of the color the SOURCE
    // live most lacks (requirement - stage supply), not the generic
    // least-supplied color (PromptResolver.php:3354).
    if ptype == "waive_required_heart_color" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let colors: Vec<String> = ab
            .get("colors")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| choices.clone());
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let mut supply: std::collections::HashMap<String, i64> = Default::default();
        if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
            for cell in stage.values() {
                if let Some(a) = cell.get("hearts").and_then(Value::as_array) {
                    for h in a {
                        if let Some(col) = s(h, "color") {
                            *supply.entry(col.to_string()).or_insert(0) +=
                                h.get("count").and_then(Value::as_i64).unwrap_or(0);
                        }
                    }
                }
            }
        }
        let mut need: std::collections::HashMap<String, i64> = Default::default();
        if let Some(lives) = seat_player.get("live_zone").and_then(Value::as_array) {
            for lc in lives {
                if s(lc, "instance_id") == Some(src_id.as_str()) {
                    if let Some(a) = lc.get("required_hearts").and_then(Value::as_array) {
                        for h in a {
                            if let Some(col) = s(h, "color") {
                                if col != "any" {
                                    *need.entry(col.to_string()).or_insert(0) +=
                                        h.get("count").and_then(Value::as_i64).unwrap_or(0);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut best: Option<(i64, String)> = None;
        for col in &colors {
            let d = need.get(col).copied().unwrap_or(0) - supply.get(col).copied().unwrap_or(0);
            if best.as_ref().map_or(true, |(bd, _)| d > *bd) {
                best = Some((d, col.clone()));
            }
        }
        if let Some((_, col)) = best {
            return Ok(json!({ "choice": col }));
        }
        return Ok(json!({ "choice": choices.first().cloned().unwrap_or_else(|| "skip".to_string()) }));
    }
    // pb2_pick_hand_success_swap pick_success step: take the WEAKEST
    // Success Live into hand (generic strongest gave up the best
    // success progress; handler pl_muse_pb2_effects.php:2221).
    if ptype == "pb2_pick_hand_success_swap" && step == "pick_success" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by_key(|c| i64_of(c, "score"));
        if let Some(c0) = cands.first() {
            if let Some(id) = s(c0, "instance_id") {
                return Ok(json!({ "card_id": id }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // player_choice: branch keys carry situational effects; generic
    // first-choice mirrored PHP timeout, not the bot
    // (PromptResolver.php:5769). Score branches: opponent-targeted
    // effects beat self-targeted; wait_low beats draw_discard at full
    // hand; draw beats wait at thin hand.
    if ptype == "player_choice" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        let mut best: Option<(i64, String)> = None;
        if let Some(obj) = ab.get("choices").and_then(Value::as_object) {
            for (key, entry) in obj {
                let eff = entry.get("effect").cloned().unwrap_or(Value::Null);
                let mut score = 0i64;
                let key_l = key.to_lowercase();
                let target = s(&eff, "target").unwrap_or("").to_string();
                if key_l.contains("opp") || target == "opponent" {
                    score += 2;
                }
                if key_l.contains("wait") && hand_n >= 6 {
                    score += 2;
                }
                if key_l.contains("draw") && hand_n < 5 {
                    score += 1;
                }
                if best.as_ref().map_or(true, |(bs, _)| score > *bs) {
                    best = Some((score, key.clone()));
                }
            }
        }
        if let Some((_, key)) = best {
            return Ok(json!({ "choice": key }));
        }
    }
    // live_cost_from_subunit_pick: slot-only; picked cost-1 becomes
    // the source's cost, bonus heart iff >=10 (PromptResolver.php:
    // 5089). Highest-cost candidate makes the payoff reachable;
    // generic card_score (-cost) inverted it.
    if ptype == "live_cost_from_subunit_pick" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty()))
            .collect();
        cands.sort_by(|a, b| i64_of(b, "cost").cmp(&i64_of(a, "cost")));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // bp7_pick_slot heart mode (bp8:heart_times): grant source hearts
    // of the chosen color xN — pick the max-deficit color vs the
    // source Live's required hearts (bp8_effects.php:2604; generic
    // least-supplied wasted it, same class as waive T256).
    if ptype == "bp7_pick_slot" && s(prompt, "bp7_action") == Some("bp8:heart_times") {
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let mut supply: std::collections::HashMap<String, i64> = Default::default();
        if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
            for cell in stage.values() {
                if let Some(a) = cell.get("hearts").and_then(Value::as_array) {
                    for h in a {
                        if let Some(col) = s(h, "color") {
                            *supply.entry(col.to_string()).or_insert(0) +=
                                h.get("count").and_then(Value::as_i64).unwrap_or(0);
                        }
                    }
                }
            }
        }
        let mut need: std::collections::HashMap<String, i64> = Default::default();
        if let Some(lives) = seat_player.get("live_zone").and_then(Value::as_array) {
            for lc in lives {
                if s(lc, "instance_id") == Some(src_id.as_str()) {
                    if let Some(a) = lc.get("required_hearts").and_then(Value::as_array) {
                        for h in a {
                            if let Some(col) = s(h, "color") {
                                if col != "any" {
                                    *need.entry(col.to_string()).or_insert(0) +=
                                        h.get("count").and_then(Value::as_i64).unwrap_or(0);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut best: Option<(i64, String)> = None;
        for ch in &choices {
            let d = need.get(ch).copied().unwrap_or(0) - supply.get(ch).copied().unwrap_or(0);
            if best.as_ref().map_or(true, |(bd, _)| d > *bd) {
                best = Some((d, ch.clone()));
            }
        }
        if let Some((_, col)) = best {
            return Ok(json!({ "choice": col }));
        }
    }
    // pos_change_opp_front_pick: slot-only; intended pick is HIGHEST
    // cost opponent member (handler hs_pb1_effects.php:1012; generic
    // -cost ranking inverted it).
    if ptype == "pos_change_opp_front_pick" {
        let front = s(prompt, "front_slot").unwrap_or("").to_string();
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "slot").map_or(false, |sl| !sl.is_empty() && sl != front)
            })
            .collect();
        cands.sort_by(|a, b| i64_of(b, "cost").cmp(&i64_of(a, "cost")));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // activated_pick_on_enter_ability: choice is an index into
    // prompt.on_enter (PromptResolver.php:5508). Printed-first may be
    // conditional-dead (its condition unmet resolves to nothing);
    // pick the first UNCONDITIONAL ability instead of always "0".
    if ptype == "activated_pick_on_enter_ability" {
        let on_enter = arr(prompt, "on_enter");
        for (i, ab) in on_enter.iter().enumerate() {
            let cond = ab.get("condition");
            let unconditional = cond.map_or(true, |c| c.is_null()
                || (c.as_str().map_or(false, |x| x.is_empty()))
                || (c.as_object().map_or(false, |o| o.is_empty())));
            if unconditional {
                return Ok(json!({ "choice": i.to_string() }));
            }
        }
        return Ok(json!({ "choice": "0" }));
    }
    // optional_wait_self_add_wr: ungated creator; yes waits self FIRST
    // then looks for a WR match (PromptResolver.php:2487) — pure loss
    // when none exists. Yes only with a matching WR card.
    if ptype == "optional_wait_self_add_wr" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let group = s(&ab, "group").unwrap_or("").to_string();
        let filter = s(&ab, "filter").unwrap_or("member").to_string();
        let type_ok = |c: &Value| -> bool {
            match filter.as_str() {
                "live" => {
                    s(c, "card_type_en") == Some("Live") || s(c, "card_type") == Some("ライブ")
                }
                _ => {
                    s(c, "card_type_en") == Some("Member")
                        || s(c, "card_type") == Some("メンバー")
                }
            }
        };
        let has_match = seat_player
            .get("waiting_room")
            .and_then(Value::as_array)
            .map_or(false, |wr| {
                wr.iter().any(|c| {
                    type_ok(c)
                        && (group.is_empty()
                            || s(c, "group") == Some(group.as_str())
                            || s(c, "subunit") == Some(group.as_str())
                            || c.get("subunits")
                                .and_then(Value::as_array)
                                .map_or(false, |a| {
                                    a.iter().any(|x| x.as_str() == Some(group.as_str()))
                                }))
                })
            });
        return Ok(json!({ "choice": if has_match { "yes" } else { "no" } }));
    }
    // optional_wait_self_energy_subunit: yes waits self to activate
    // `count` Energy (PromptResolver.php:1844). Worth it only when the
    // subunit count (incl. self) reaches 2.
    if ptype == "optional_wait_self_energy_subunit" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let subunit = s(&ab, "subunit")
            .or_else(|| s(prompt, "subunit"))
            .unwrap_or("")
            .to_string();
        let matches = |c: &Value| {
            !subunit.is_empty()
                && (s(c, "subunit") == Some(subunit.as_str())
                    || s(c, "group") == Some(subunit.as_str())
                    || c.get("subunits")
                        .and_then(Value::as_array)
                        .map_or(false, |a| {
                            a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                        }))
        };
        let n = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(0i64, |stage| {
                stage.values().filter(|c| matches(c)).count() as i64
            });
        return Ok(json!({ "choice": if n >= 2 { "yes" } else { "no" } }));
    }
    // optional_wait_members_draw confirm: yes opens wait_members_pick
    // (dedicated weakest branch exists). Decline when no OTHER member
    // can be waited (waiting only self to draw 1 is a bad trade).
    if ptype == "optional_wait_members_draw"
        && choices.iter().any(|c| c == "yes")
        && step != "pick_wait"
        && step != "wait_members_pick"
    {
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let others = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(0i64, |stage| {
                stage
                    .values()
                    .filter(|c| {
                        c.is_object()
                            && s(c, "instance_id") != Some(src_id.as_str())
                            && c.get("active").and_then(Value::as_bool).unwrap_or(true)
                    })
                    .count() as i64
            });
        return Ok(json!({ "choice": if others >= 1 { "yes" } else { "no" } }));
    }
    // opponent_choice: responder (us) picks a branch; generic took
    // first choice (discard-self branches burned our hand). Avoid
    // responder-discard effects; prefer draw/other branches.
    if ptype == "opponent_choice" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let mut fallback: Option<String> = None;
        if let Some(obj) = ab.get("choices").and_then(Value::as_object) {
            for (key, entry) in obj {
                let eff = entry.get("effect").cloned().unwrap_or(Value::Null);
                let et = s(&eff, "type").unwrap_or("").to_string();
                if fallback.is_none() {
                    fallback = Some(key.clone());
                }
                if !et.contains("discard") {
                    return Ok(json!({ "choice": key }));
                }
            }
        }
        if let Some(key) = fallback {
            return Ok(json!({ "choice": key }));
        }
        return Ok(json!({ "choice": choices.first().cloned().unwrap_or_else(|| "skip".to_string()) }));
    }
    // sbp5_pick_saint_snow_position: mover sends the picked member to
    // the first other slot in [center,left,right] order
    // (s_bp5_effects.php:181) — picking the Center member DEMOTES it.
    // Pick the strongest non-Center candidate instead.
    if ptype == "sbp5_pick_saint_snow_position" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "slot").map_or(false, |sl| !sl.is_empty() && sl != "center")
                    && s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // optional_pay_energy_live_success: yes pays pay_cost (default 6!)
    // for +1 score (PromptResolver.php:2863). Only pay when cheap;
    // burning 3-6 energy for a flat point is net-negative blind.
    if ptype == "optional_pay_energy_live_success"
        && choices.iter().any(|c| c == "yes")
    {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let cost = prompt
            .get("pay_cost")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("cost").and_then(Value::as_i64))
            .unwrap_or(6);
        return Ok(json!({ "choice": if cost <= 2 { "yes" } else { "no" } }));
    }
    // optional_wait_subunit_opp_active confirm: yes waits OWN subunit
    // member(s) first; with no active opponent member the trade is
    // pure loss (PromptResolver.php:1935 chain). Decline then.
    if ptype == "optional_wait_subunit_opp_active" {
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let opp_active = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("stage"))
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                })
            });
        return Ok(json!({ "choice": if opp_active { "yes" } else { "no" } }));
    }
    // optional_wait_self_surveil: handler waits self BEFORE the
    // deck<=1 bail-out (PromptResolver.php:3688). Decline on thin deck.
    if ptype == "optional_wait_self_surveil" {
        let deck_n = seat_player
            .get("main_deck")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        return Ok(json!({ "choice": if deck_n >= 2 { "yes" } else { "no" } }));
    }
    // optional_wait_self (plain then-variant): yes waits the source
    // for its then-modifier (PromptResolver.php:1665). Accept only
    // when the then-value covers the source's lost contribution
    // (hearts + blade); unknown then types default to yes.
    if ptype == "optional_wait_self" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let src = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .and_then(|stage| {
                stage
                    .values()
                    .find(|cell| s(cell, "instance_id") == Some(src_id.as_str()))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let hearts_of = |c: &Value| -> i64 {
            c.get("hearts")
                .and_then(Value::as_array)
                .map_or(0, |a| {
                    a.iter()
                        .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                        .sum()
                })
        };
        let contribution = hearts_of(&src) + i64_of(&src, "blade");
        let then = ab.get("then").cloned().unwrap_or(Value::Null);
        let then_val: Option<i64> = match s(&then, "type") {
            Some("grant_bonus_hearts") => Some(
                then.get("hearts")
                    .and_then(Value::as_array)
                    .map_or(0, |a| {
                        a.iter()
                            .map(|h| {
                                h.get("count").and_then(Value::as_i64)
                                    .unwrap_or_else(|| h.as_i64().unwrap_or(0))
                            })
                            .sum()
                    }),
            ),
            Some("blade_bonus") => Some(then.get("amount").and_then(Value::as_i64).unwrap_or(1)),
            _ => None,
        };
        let yes = then_val.map_or(true, |v| v >= contribution);
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // optional_unstack_toggle_subunit confirm: yes unstacks BEFORE
    // checking any toggle target exists (pl_muse_pb2_effects.php:
    // 2427) — decline when no other subunit member is on stage.
    if ptype == "optional_unstack_toggle_subunit" {
        let subunit = s(prompt, "subunit").unwrap_or("Printemps").to_string();
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let matches = |c: &Value| {
            s(c, "subunit") == Some(subunit.as_str())
                || s(c, "group") == Some(subunit.as_str())
                || c.get("subunits")
                    .and_then(Value::as_array)
                    .map_or(false, |a| {
                        a.iter().any(|x| x.as_str() == Some(subunit.as_str()))
                    })
        };
        let others = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .map_or(0i64, |stage| {
                stage
                    .values()
                    .filter(|c| {
                        c.is_object()
                            && s(c, "instance_id") != Some(src_id.as_str())
                            && matches(c)
                    })
                    .count() as i64
            });
        return Ok(json!({ "choice": if others >= 1 { "yes" } else { "no" } }));
    }
    // optional_wait_self_draw_discard_unless_baton: mismatch case is
    // wait+draw+forced-discard (PromptResolver.php:1805). Accept only
    // on baton match or with a hand that can spare the discard.
    if ptype == "optional_wait_self_draw_discard_unless_baton" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let want_sub = s(&ab, "batonsubunit")
            .or_else(|| s(&ab, "baton_subunit"))
            .unwrap_or("")
            .to_string();
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let src = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .and_then(|stage| {
                stage
                    .values()
                    .find(|cell| s(cell, "instance_id") == Some(src_id.as_str()))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let baton_match = !want_sub.is_empty()
            && s(&src, "baton_from_subunit") == Some(want_sub.as_str());
        let hand_n = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        let yes = baton_match || hand_n >= 3;
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // Stage-grant slot picks (handlers read {slot} only): summaries
    // hide orientation/hearts, so generic ranking wastes grants on
    // Waited members. Prefer the strongest ACTIVE candidate's slot.
    if matches!(
        ptype.as_str(),
        "live_start_wr_group_member_count_pick_heart"
            | "live_start_edel_note_dual_pick_buff"
            | "cl1_pick_stage_member_blade"
            | "sbp5_pick_stage_member_blade"
            | "treat_pick_group_member_hearts_as"
    ) || (ptype == "optional_wr_member_deck_top_blade" && step == "pick_stage_blade")
    {
        let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
        let is_active_slot = |slot: &str| -> bool {
            stage
                .get(slot)
                .map_or(false, |cell| {
                    cell.is_object()
                        && cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                })
        };
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty()))
            .collect();
        cands.sort_by(|a, b| card_score(b).cmp(&card_score(a)));
        let pick = cands
            .iter()
            .find(|c| s(c, "slot").map_or(false, |sl| is_active_slot(sl)))
            .or_else(|| cands.first());
        if let Some(c0) = pick {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // pr_vol9_wait_opp_max_blade: wait the HIGHEST original-blade
    // legal opponent member (handler pr_vol9_effects.php:536; generic
    // -cost ranking inverted it).
    if ptype == "pr_vol9_wait_opp_max_blade" {
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| s(c, "slot").map_or(false, |sl| !sl.is_empty()))
            .collect();
        cands.sort_by(|a, b| {
            i64_of(b, "blade")
                .cmp(&i64_of(a, "blade"))
                .then(card_score(b).cmp(&card_score(a)))
        });
        if let Some(c0) = cands.first() {
            if let Some(slot) = s(c0, "slot") {
                return Ok(json!({ "slot": slot }));
            }
        }
        return Ok(json!({ "choice": "skip" }));
    }
    // bp5_pick_kasumi_reveal: grant = 1 heart of EACH color present on
    // the picked card (n_bp5_effects.php:118); summaries hide hearts,
    // so resolve distinct colors from the template by card_no. Also
    // always send singular {card_id} (handler reads only that; the
    // ability.max_members count shadow made generic send card_ids
    // -> silent full skip).
    if ptype == "bp5_pick_kasumi_reveal" {
        if let Some(cache_ref) = cache.as_deref() {
            let distinct = |c: &Value| -> i64 {
                let Some(no) = s(c, "card_no") else { return 0 };
                cache_ref
                    .templates
                    .iter()
                    .find(|t| t.card_no.as_ref() == no)
                    .and_then(|t| t.base_heart.as_ref())
                    .map_or(0, |bh| bh.hearts.values().filter(|&&n| n > 0).count() as i64)
            };
            let mut cands: Vec<&Value> = arr(prompt, "candidates")
                .iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            cands.sort_by(|a, b| {
                distinct(b)
                    .cmp(&distinct(a))
                    .then(card_score(b).cmp(&card_score(a)))
            });
            if let Some(c0) = cands.first() {
                if let Some(id) = s(c0, "instance_id") {
                    return Ok(json!({ "card_id": id }));
                }
            }
            return Ok(json!({ "choice": "skip" }));
        }
    }
    // optional_named_live_zone_from_hand confirm: handler throws
    // 'Live storage is full' at 3 face-up lives (effects.php:3489);
    // ungated creator only checks holding the named Live. Decline
    // when storage is full (the one remaining throw-loop shape).
    if ptype == "optional_named_live_zone_from_hand"
        && choices.iter().any(|c| c == "yes")
    {
        let zone_n = seat_player
            .get("live_zone")
            .and_then(Value::as_array)
            .map_or(0i64, |a| a.len() as i64);
        return Ok(json!({ "choice": if zone_n >= 3 { "no" } else { "yes" } }));
    }
    // bp5_wait_self_opp_exact_blade: yes waits OWN source to wait an
    // exact-blade opponent (n_bp5_effects.php:1032). Only worth it
    // when the source contributes no hearts/blade this Live (or is
    // already waited); handler self-guards only the no-target case.
    if ptype == "bp5_wait_self_opp_exact_blade" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let exact_blade = prompt
            .get("exact_blade")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("exact_blade").and_then(Value::as_i64))
            .unwrap_or(0);
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let has_target = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("stage"))
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                        && i64_of(cell, "blade") == exact_blade
                })
            });
        let src_id = s(prompt, "source_id").unwrap_or("").to_string();
        let src = seat_player
            .get("stage")
            .and_then(Value::as_object)
            .and_then(|stage| {
                stage
                    .values()
                    .find(|cell| s(cell, "instance_id") == Some(src_id.as_str()))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let src_hearts: i64 = src
            .get("hearts")
            .and_then(Value::as_array)
            .map_or(0, |a| {
                a.iter()
                    .map(|h| h.get("count").and_then(Value::as_i64).unwrap_or(0))
                    .sum()
            });
        let src_waited = !src
            .get("active")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let yes = has_target && (src_hearts == 0 || src_waited);
        return Ok(json!({ "choice": if yes { "yes" } else { "no" } }));
    }
    // optional_opp_wr_members_to_deck_bottom_then_wait: choices are
    // [yes, skip] (no "no") so the yes/no branch never fired and the
    // tail buried on the confirm prompt itself — highest-cost
    // disruption burial when a legal wait target exists, else skip
    // (pr_vol9_effects.php:445; CPU cost-desc).
    if ptype == "optional_opp_wr_members_to_deck_bottom_then_wait" {
        let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
        let max_blade = prompt
            .get("max_blade")
            .and_then(Value::as_i64)
            .or_else(|| ab.get("max_original_blade").and_then(Value::as_i64))
            .unwrap_or(3);
        let opp_pid = if seat_pid == "p1" { "p2" } else { "p1" };
        let has_target = state
            .get("players")
            .and_then(|p| p.get(opp_pid))
            .and_then(|p| p.get("stage"))
            .and_then(Value::as_object)
            .map_or(false, |stage| {
                stage.values().any(|cell| {
                    cell.is_object()
                        && cell.get("active").and_then(Value::as_bool).unwrap_or(true)
                        && i64_of(cell, "blade") <= max_blade
                })
            });
        if !has_target {
            return Ok(json!({ "choice": "skip" }));
        }
        let need = prompt_pick_count(prompt, 1).max(1);
        let mut cands: Vec<&Value> = arr(prompt, "candidates")
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| Some(id) != failed_instance.as_deref())
            })
            .collect();
        cands.sort_by(|a, b| {
            i64_of(b, "cost")
                .cmp(&i64_of(a, "cost"))
                .then(i64_of(b, "blade").cmp(&i64_of(a, "blade")))
        });
        let ids: Vec<String> = cands
            .iter()
            .take(need)
            .filter_map(|c| s(c, "instance_id").map(str::to_string))
            .collect();
        return Ok(json!({ "card_ids": ids }));
    }
    // Heart-fit Live picks (surveil/yell-deck-top/wr-position/to-zone):
    // summaries hide hearts AND requirements; resolve the template
    // need_heart by card_no and score by fit vs stage supply.
    if matches!(
        ptype.as_str(),
        "surveil_pick_one_deck_top"
            | "live_success_pick_yell_deck_top"
            | "bp5_wr_live_deck_position"
            | "hs_pick_wr_live_to_zone"
    ) {
        if let Some(cache_ref) = cache.as_deref() {
            // Stage supply by HeartColor (PHP color names -> enum).
            let mut supply: std::collections::HashMap<crate::card::HeartColor, i64> =
                Default::default();
            if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
                for cell in stage.values() {
                    if let Some(a) = cell.get("hearts").and_then(Value::as_array) {
                        for h in a {
                            let col_name = s(h, "color").unwrap_or("").to_lowercase();
                            let hc = match col_name.as_str() {
                                "pink" => Some(crate::card::HeartColor::Heart01),
                                "red" => Some(crate::card::HeartColor::Heart02),
                                "yellow" => Some(crate::card::HeartColor::Heart03),
                                "green" => Some(crate::card::HeartColor::Heart04),
                                "blue" => Some(crate::card::HeartColor::Heart05),
                                "purple" => Some(crate::card::HeartColor::Heart06),
                                other if other.starts_with("heart") => {
                                    Some(crate::card::parse_heart_color(other))
                                }
                                _ => None,
                            };
                            if let Some(hc) = hc {
                                *supply.entry(hc).or_insert(0) +=
                                    h.get("count").and_then(Value::as_i64).unwrap_or(0);
                            }
                        }
                    }
                }
            }
            // Pool: look_cards (full dicts) when present, else candidates.
            let look = arr(prompt, "look_cards");
            let pool: Vec<&Value> = if !look.is_empty() {
                look.iter().collect()
            } else {
                arr(prompt, "candidates").iter().collect()
            };
            let fit_value = |c: &Value| -> i64 {
                let score = i64_of(c, "score");
                let Some(no) = s(c, "card_no") else { return score };
                let covered = cache_ref
                    .templates
                    .iter()
                    .find(|t| t.card_no.as_ref() == no)
                    .and_then(|t| t.need_heart.as_ref())
                    .map_or(false, |nh| {
                        nh.hearts.iter().all(|(col, n)| {
                            *col == crate::card::HeartColor::Heart00
                                || supply.get(col).copied().unwrap_or(0) >= i64::from(*n)
                        })
                    });
                score + if covered { 2 } else { 0 }
            };
            let mut cands: Vec<&Value> = pool
                .into_iter()
                .filter(|c| {
                    s(c, "instance_id")
                        .map_or(false, |id| Some(id) != failed_instance.as_deref())
                })
                .collect();
            if !cands.is_empty() {
                cands.sort_by(|a, b| {
                    fit_value(b)
                        .cmp(&fit_value(a))
                        .then(i64_of(b, "score").cmp(&i64_of(a, "score")))
                });
                if let Some(c0) = cands.first() {
                    // Decline path only where the handler accepts skip
                    // gracefully (optional yell pick / surveil pick).
                    let worthless = i64_of(c0, "score") <= 1;
                    let skip_ok = matches!(
                        ptype.as_str(),
                        "live_success_pick_yell_deck_top" | "surveil_pick_one_deck_top"
                    );
                    if worthless && skip_ok {
                        return Ok(json!({ "choice": "skip" }));
                    }
                    if let Some(id) = s(c0, "instance_id") {
                        return Ok(json!({ "card_id": id }));
                    }
                }
                return Ok(json!({ "choice": "skip" }));
            }
        }
    }
    // choose_heart_mus_member: grant lands on the first μ's member and
    // counts toward Live requirements — pick max requirement deficit
    // (need - supply), not least-supplied (PromptResolver.php:3248).
    if ptype == "choose_heart_mus_member" {
        let mut supply: std::collections::HashMap<String, i64> = Default::default();
        let mut need: std::collections::HashMap<String, i64> = Default::default();
        if let Some(stage) = seat_player.get("stage").and_then(Value::as_object) {
            for cell in stage.values() {
                if let Some(a) = cell.get("hearts").and_then(Value::as_array) {
                    for h in a {
                        if let Some(col) = s(h, "color") {
                            *supply.entry(col.to_string()).or_insert(0) +=
                                h.get("count").and_then(Value::as_i64).unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(lives) = seat_player.get("live_zone").and_then(Value::as_array) {
            for lc in lives {
                if let Some(a) = lc.get("required_hearts").and_then(Value::as_array) {
                    for h in a {
                        if let Some(col) = s(h, "color") {
                            if col != "any" {
                                *need.entry(col.to_string()).or_insert(0) +=
                                    h.get("count").and_then(Value::as_i64).unwrap_or(0);
                            }
                        }
                    }
                }
            }
        }
        let mut best: Option<(i64, String)> = None;
        for ch in &choices {
            let d = need.get(ch).copied().unwrap_or(0) - supply.get(ch).copied().unwrap_or(0);
            if best.as_ref().map_or(true, |(bd, _)| d > *bd) {
                best = Some((d, ch.clone()));
            }
        }
        if let Some((_, col)) = best {
            return Ok(json!({ "choice": col }));
        }
    }
    // Yes/no optional prompts. PHP expects more than the choice on "yes":
    // `pay: true` when the prompt carries an energy cost (`needs_pay`), and
    // `discard_ids` when it carries a discard cost (exact count enforced).
    if !pick_step
        && choices.iter().any(|c| c == "yes")
        && choices.iter().any(|c| c == "no")
    {
        let hand: Vec<Value> = seat_player
            .get("hand")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let hand_n = hand.len();
        let discard_need = prompt
            .get("discard_count")
            .and_then(Value::as_i64)
            .or_else(|| prompt.get("need").and_then(Value::as_i64))
            .or_else(|| {
                prompt
                    .get("ability")
                    .and_then(|a| a.get("discard"))
                    .and_then(Value::as_i64)
            });
        let yes = if ptype.contains("discard") && discard_need.is_none() {
            // Pure yes/no discard optionals (no attached pick step): only
            // pay when the hand can spare a card.
            hand_n > 3
        } else if ptype.contains("discard") {
            // Exact-need discard optionals: accept whenever the hand can
            // pay the exact count (the old hand>3 gate silently declined
            // winnable effects whenever need was known but prompt.need
            // was absent; tranche-5 audit).
            hand_n as i64 >= discard_need.unwrap_or(0)
        } else if ptype.contains("pay_energy") {
            // Handler cost: `optional_pay_energy_on_enter` reads
            // prompt.pay_cost ?? ability.cost ?? 0 and throws unless
            // active >= cost; `optional_pay_energy_if_baton` reads
            // ability.cost ?? 1. The old hardcoded `active >= 2`
            // wrongly declined cost-1 prompts at 1 active and illegally
            // accepted cost-3 prompts at 2 (PHP "Need $cost active").
            let ez = seat_player
                .get("energy_zone")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let active = ez
                .iter()
                .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                .count() as i64;
            let cost = prompt
                .get("pay_cost")
                .and_then(Value::as_i64)
                .or_else(|| {
                    prompt
                        .get("ability")
                        .and_then(|a| a.get("cost"))
                        .and_then(Value::as_i64)
                })
                .unwrap_or(1);
            active >= cost
        } else {
            true
        };
        let mut data = json!({ "choice": if yes { "yes" } else { "no" } });
        if yes {
            if prompt.get("needs_pay").and_then(Value::as_bool).unwrap_or(false) {
                data["pay"] = json!(true);
            }
            let ab = prompt.get("ability").cloned().unwrap_or(Value::Null);
            let need = prompt
                .get("discard_count")
                .and_then(Value::as_u64)
                .or_else(|| prompt.get("need").and_then(Value::as_u64))
                .or_else(|| ab.get("discard").and_then(Value::as_u64))
                .unwrap_or(0) as usize;
            if need > 0 && !hand.is_empty() {
                let mut ranked: Vec<(i64, Value)> =
                    hand.iter().map(|c| (card_score(c), c.clone())).collect();
                ranked.sort_by_key(|(sc, _)| *sc);
                let ids: Vec<String> = ranked
                    .iter()
                    .take(need)
                    .filter_map(|(_, c)| s(c, "instance_id").map(str::to_string))
                    .collect();
                data["discard_ids"] = json!(ids);
            }
        }
        return Ok(data);
    }

    // Heart-color / slot choice prompts (string choices, no card dicts).
    if !choices.is_empty() && candidates.is_empty() {
        let heart_words = ["pink", "purple", "red", "blue", "green", "yellow", "orange"];
        if choices.iter().all(|c| heart_words.contains(&c.as_str())) {
            return Ok(json!({ "choice": pick_heart_color(&choices, &seat_player) }));
        }
        if choices.iter().all(|c| ["top", "bottom"].contains(&c.as_str())) {
            // Deck-position steps (e.g. ssd1 deck_pos): bottom is the
            // safe default their CPU also picks.
            return Ok(json!({ "choice": "bottom" }));
        }
        if choices.iter().all(|c| ["left", "center", "right"].contains(&c.as_str())) {
            let stage = seat_player.get("stage").cloned().unwrap_or(Value::Null);
            for slot in ["center", "left", "right"] {
                if choices.iter().any(|c| c == slot)
                    && stage.get(slot).map_or(true, Value::is_null)
                {
                    return Ok(json!({ "choice": slot }));
                }
            }
            return Ok(json!({ "choice": choices[0].clone() }));
        }
        // Generic string choice: first option after yes/no handling above.
        return Ok(json!({ "choice": choices[0].clone() }));
    }

    if candidates.is_empty() {
        // Last-resort generic payloads by prompt shape.
        if prompt.get("optional").and_then(Value::as_bool).unwrap_or(false) {
            return Ok(json!({ "choice": "skip" }));
        }
        return Err(format!("unmapped_prompt_type:{ptype}"));
    }

    // Server-side eligibility lists (pick_looked_deck_hand et al.):
    // restrict the pool to eligible_ids when PHP provides them.
    // Empty eligible list (creator marks the prompt optional then):
    // the handler only accepts skip/confirm — inventing a pick throws
    // "Card not eligible to pick" (attributed live: the dominant
    // resolve_prompt error class). Never fall through unfiltered.
    if let Some(elig) = prompt.get("eligible_ids").and_then(Value::as_array) {
        let elig_set: std::collections::HashSet<&str> =
            elig.iter().filter_map(Value::as_str).collect();
        let kept: Vec<Value> = candidates
            .iter()
            .filter(|c| {
                s(c, "instance_id").map_or(false, |id| elig_set.contains(id))
            })
            .cloned()
            .collect();
        if kept.is_empty() {
            log::debug!(
                "[llcg] eligible_ids present but no candidate matches (elig={} optional={}) -> skip",
                elig.len(),
                prompt.get("optional").and_then(Value::as_bool).unwrap_or(false)
            );
            return Ok(json!({ "choice": "skip" }));
        }
        candidates = kept;
    }
    // Rotation on rejection: drop the instance PHP just refused
    // ("Card not eligible to pick" / "Invalid hand card") and walk to
    // the next-ranked candidate instead of repeating the same payload.
    if let Some(bad) = &failed_instance {
        let kept: Vec<Value> = candidates
            .iter()
            .filter(|c| s(c, "instance_id") != Some(bad.as_str()))
            .cloned()
            .collect();
        if !kept.is_empty() {
            candidates = kept;
        }
    }
    let need = prompt_pick_count(prompt, 1).min(candidates.len());
    // Tier-4 prompt-time pick simulation (single-pick classes):
    // leaf-score manual mutations instead of the generic scorer.
    if need == 1
        && ["pick_wr_to_hand", "pick_looked_deck_hand", "pick_judge_success_live", "optional_wr_to_deck_top", "pick_wr_leave_stage_add"]
            .contains(&ptype.as_str())
    {
        if let Some(cache) = cache.as_deref_mut() {
            if let Some(id) = simulate_pick_choice(cache, req, prompt, &candidates) {
                return Ok(json!({ "card_id": id }));
            }
        }
    }
    // Tier-4 prompt-time: score discards with the bot's evaluator on
    // the reconstructed state instead of the generic cheapest-first
    // heuristic (mandatory discards are the most-sighted prompt class).
    if is_discard {
        if let Some(cache) = cache {
            if let Some(ids) =
                simulate_discard_pick(cache, req, need, failed_instance.as_deref())
            {
                return Ok(json!({ "discard_ids": ids }));
            }
        }
    }
    let mut ranked: Vec<(i64, Value)> = candidates
        .iter()
        .map(|c| (card_score(c), c.clone()))
        .collect();
    if is_discard {
        ranked.sort_by_key(|(sc, _)| *sc);
    } else {
        ranked.sort_by(|a, b| b.0.cmp(&a.0));
    }
    let picked_cards: Vec<Value> = ranked.iter().take(need).map(|(_, c)| c.clone()).collect();
    let picked: Vec<String> = picked_cards
        .iter()
        .filter_map(|c| s(c, "instance_id").map(str::to_string))
        .collect();
    if picked.is_empty() {
        return Err(format!("unmapped_prompt_type:{ptype}"));
    }
    // Slot-targeted picks carry the slot alongside the card id.
    let slot = picked_cards
        .first()
        .and_then(|c| s(c, "slot"))
        .map(str::to_string);

    if is_discard && !failed.iter().any(|k| k == "discard_ids") {
        return Ok(json!({ "discard_ids": picked }));
    }
    if need == 1 && !failed.iter().any(|k| k == "card_id") {
        let mut data = json!({ "card_id": picked[0].clone() });
        if let Some(slot) = slot {
            data["slot"] = json!(slot);
        }
        return Ok(data);
    }
    let mut data = json!({ "card_ids": picked });
    if let Some(slot) = slot {
        data["slot"] = json!(slot);
    }
    Ok(data)
}

fn pick_heart_color(choices: &[String], seat_player: &Value) -> String {
    // Prefer the color our stage supplies least (live-set need), tie-break
    // by hand supply. Crude but deterministic.
    let mut supply: HashMap<String, i64> = HashMap::new();
    if let Some(stage) = seat_player.get("stage") {
        for slot in ["left", "center", "right"] {
            if let Some(hearts) = stage.get(slot).and_then(|c| c.get("hearts")).and_then(Value::as_array) {
                for h in hearts {
                    if let Some(col) = s(h, "color") {
                        *supply.entry(col.to_string()).or_default() +=
                            h.get("count").and_then(Value::as_i64).unwrap_or(0);
                    }
                }
            }
        }
    }
    choices
        .iter()
        .min_by_key(|c| (*supply.get(c.as_str()).unwrap_or(&0), c.as_str()))
        .map(|c| c.to_string())
        .unwrap_or_else(|| choices[0].clone())
}

// ---------------------------------------------------------------------------
// Main pick
// ---------------------------------------------------------------------------

/// Pick one PHP action for this request. Returns the full response JSON
/// (`{"type":..,"data":..,"meta":..}` or `{"error":..,"meta":..}`).
pub fn pick_action(cache: &mut RoomCache, req: &BridgeRequest) -> Value {
    let t0 = std::time::Instant::now();
    let mut meta = json!({
        "bot": req.bot,
        "rust_action": Value::Null,
        "prompt_type": Value::Null,
        "unmapped": false,
    });
    match pick_inner(cache, req, &mut meta) {
        Ok((typ, data)) => {
            meta["latency_ms"] = json!(t0.elapsed().as_millis() as u64);
            json!({ "type": typ, "data": data, "meta": meta })
        }
        Err(e) => {
            meta["latency_ms"] = json!(t0.elapsed().as_millis() as u64);
            json!({ "error": e, "meta": meta })
        }
    }
}

fn pick_inner(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    meta: &mut Value,
) -> Result<(String, Value), String> {
    let state = &req.state;
    if s(state, "status") == Some("finished") {
        return Err("finished".into());
    }
    let php_phase = s(state, "phase").unwrap_or("").to_string();
    let seat_pid = req.seat.clone();
    let opp_pid = req.opp_id().to_string();
    let kind = BotKind::parse(&req.bot);

    // Pending prompt owned by our seat (any phase).
    if let Some(prompt) = state.get("pending_prompt") {
        if !prompt.is_null() {
            let responder = s(prompt, "responder")
                .or_else(|| s(prompt, "owner"))
                .unwrap_or("");
            if responder == seat_pid.as_str() {
                meta["prompt_type"] = json!(s(prompt, "type").unwrap_or(""));
                let data = answer_prompt(req, state, prompt, Some(cache)).map_err(|e| {
                    if e.starts_with("unmapped_prompt_type") {
                        meta["unmapped"] = json!(true);
                    }
                    e
                })?;
                return Ok(("resolve_prompt".into(), data));
            }
        }
    }

    // Live-show presentation acks are idempotent server-side; the harness
    // normally sends them itself, but answering here keeps a bridge-only
    // driver able to advance Performance.
    if let Some(show) = state.get("live_show") {
        if !show.is_null() && s(show, "stage") != Some("done") {
            let stage_seq = i64_of(show, "stage_seq");
            return Ok((
                "live_show_ack".into(),
                json!({ "stage_seq": stage_seq }),
            ));
        }
    }

    // Coin flip / first-player election (PHP setup, no Rust model needed).
    if php_phase == "coin_flip" {
        let cf = state.get("coin_flip").cloned().unwrap_or(Value::Null);
        let ready = cf
            .get("ready")
            .and_then(|r| r.get(seat_pid.as_str()))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !ready {
            return Ok(("ack_coin_flip".into(), json!({})));
        }
        let winner = s(&cf, "winner").unwrap_or("").to_string();
        if winner == seat_pid {
            let first = s(state, "first_player").unwrap_or("").to_string();
            let _ = first;
            // BotKind election on a two-option action list.
            let mut gs_tmp = minimal_gs(cache, req)?;
            let acts = vec![
                dummy_action(ActionType::ChooseFirstAttacker, "first"),
                dummy_action(ActionType::ChooseSecondAttacker, "second"),
            ];
            let me = req.seat_idx();
            let chosen = kind.choose_first_attacker(&gs_tmp, &acts);
            let _ = me;
            gs_tmp.current_phase = Phase::ChooseFirstAttacker;
            let pick_first = chosen.action_type == ActionType::ChooseFirstAttacker;
            let first_pid = if pick_first { seat_pid.clone() } else { opp_pid.clone() };
            return Ok((
                "choose_first_player".into(),
                json!({ "first_player": first_pid }),
            ));
        }
        return Err("waiting_coin_flip".into());
    }

    // Mulligan (PHP setup phase; loop-execute the Rust chooser locally).
    if php_phase == "setup" {
        let ready = state
            .get("players")
            .and_then(|p| p.get(seat_pid.as_str()))
            .and_then(|p| p.get("ready_mulligan"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if ready {
            return Err("waiting_mulligan".into());
        }
        let mut tr = translate(cache, req)?;
        let me = req.seat_idx();
        let picked = loop_select(&mut tr.gs, me, kind, Route::Mulligan);
        let card_ids: Vec<String> = picked
            .iter()
            .filter_map(|&i| tr.our_hand_instances.get(i).cloned())
            .collect();
        return Ok(("mulligan".into(), json!({ "card_ids": card_ids })));
    }

    // Live set (sequential by active_player / live_ready).
    if php_phase == "live_set" {
        let live_ready = state.get("live_ready").cloned().unwrap_or(Value::Null);
        let first_pid = s(state, "first_player").unwrap_or("p1").to_string();
        let second_pid = if first_pid == "p1" { "p2" } else { "p1" };
        let current = if !live_ready
            .get(first_pid.as_str())
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            first_pid.clone()
        } else if !live_ready
            .get(second_pid)
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            second_pid.to_string()
        } else {
            String::new()
        };
        if current != seat_pid {
            return Err("waiting_live_set".into());
        }
        let already = state
            .get("players")
            .and_then(|p| p.get(seat_pid.as_str()))
            .and_then(|p| p.get("live_zone"))
            .and_then(Value::as_array)
            .map_or(0, |a| a.len());
        if already > 0 {
            return Ok(("end_live_set".into(), json!({})));
        }
        let mut tr = translate(cache, req)?;
        let me = req.seat_idx();
        let picked = loop_select(&mut tr.gs, me, kind, Route::LiveSet);
        let card_ids: Vec<String> = picked
            .iter()
            .filter_map(|&i| tr.our_hand_instances.get(i).cloned())
            .collect();
        if card_ids.is_empty() {
            return Ok(("end_live_set".into(), json!({})));
        }
        return Ok(("set_live_cards".into(), json!({ "card_ids": card_ids })));
    }

    // Main phase.
    let active_pid = s(state, "active_player").unwrap_or("").to_string();
    if matches!(php_phase.as_str(), "main_first" | "main_second" | "active_first" | "active_second")
        && active_pid == seat_pid
    {
        let tr = translate(cache, req)?;
        let me = req.seat_idx();
        // Type-check the reconstructed side to act matches our seat.
        debug_assert_eq!(tr.gs.active_player_index(), me);
        let mut actions = generate_possible_actions(&tr.gs);
        // Harness feedback: drop the exact rejected candidate.
        if let Some(fb) = &req.feedback {
            let f_type = s(fb, "failed_type").unwrap_or("").to_string();
            let f_card = s(fb, "failed_card_id").unwrap_or("").to_string();
            let f_slot = s(fb, "failed_slot").unwrap_or("").to_string();
            if !f_type.is_empty() {
                actions.retain(|a| {
                    let (t, inst, slot) = rust_signature(a, &tr);
                    !(t == f_type && (f_card.is_empty() || inst.as_deref() == Some(f_card.as_str()))
                        && (f_slot.is_empty() || slot.as_deref() == Some(f_slot.as_str())))
                });
            }
        }
        // Legality pre-filter: drop UseAbility actions the PHP referee
        // will certainly reject (once-per-turn spent, max-uses exhausted,
        // unpayable discard, unmet success-score gate), judged from the
        // PHP ability dict + member counters in the filtered state.
        actions.retain(|a| php_ability_still_legal(a, &tr, state, &seat_pid));
        if actions.is_empty() {
            return Ok(("end_main".into(), json!({})));
        }
        let action = bot_pick(&tr.gs, &actions, me, kind, Route::Action);
        meta["rust_action"] = json!(format!("{:?}", action.action_type));
        if let Some(p) = action.parameters.as_ref() {
            meta["rust_params"] = json!({
                "card_no": p.card_no.clone(),
                "ability_index": p.ability_index,
                "stage_area": p.stage_area.clone(),
                "use_baton_touch": p.use_baton_touch,
                "card_indices": p.card_indices.as_ref().map(|v| v.to_vec()),
            });
        }
        return map_main_action(&action, &tr, state, &seat_pid, kind, me);
    }

    Err(format!("not_our_turn phase={php_phase} active={active_pid}"))
}

fn zone_summary(gs: &GameState, db: &CardDatabase) -> Value {
    let one = |p: &Player| {
        let no = |id: i16| {
            db.get_card(id)
                .map(|c| c.card_no.to_string())
                .unwrap_or_else(|| "?".to_string())
        };
        let mut printed: std::collections::BTreeMap<String, i64> = Default::default();
        let mut mods_map: std::collections::BTreeMap<String, i64> = Default::default();
        for &sid in p.stage.stage.iter().filter(|&&c| c >= 0) {
            if let Some(card) = db.get_card(sid) {
                if let Some(bh) = &card.base_heart {
                    for (col, n) in bh.hearts.iter() {
                        *printed.entry(format!("{col:?}")).or_default() += *n as i64;
                    }
                }
            }
            if let Some(per_color) = gs.mods.heart_modifiers.get(&sid) {
                for (col, entry) in per_color {
                    let t = entry.total() as i64;
                    if t != 0 {
                        *mods_map.entry(format!("{col:?}")).or_default() += t;
                    }
                }
            }
        }
        let mut yell: std::collections::BTreeMap<String, i64> = Default::default();
        for &rid in gs
            .initial_yell_revealed_cards
            .iter()
            .chain(gs.revealed_cards.iter())
        {
            if let Some(card) = db.get_card(rid) {
                if let Some(bh) = &card.base_heart {
                    for (col, n) in bh.hearts.iter() {
                        *yell.entry(format!("{col:?}")).or_default() += *n as i64;
                    }
                }
            }
        }
        let needs: Vec<Value> = p
            .live_card_zone
            .cards
            .iter()
            .filter_map(|&id| {
                let card = db.get_card(id)?;
                let mut need_obj = serde_json::Map::new();
                if let Some(nh) = &card.need_heart {
                    for (col, n) in nh.hearts.iter() {
                        need_obj.insert(format!("{col:?}"), json!(*n));
                    }
                }
                Some(json!({
                    "card_no": card.card_no.to_string(),
                    "score": card.score,
                    "needs": Value::Object(need_obj),
                }))
            })
            .collect();
        let blade_printed: i64 = p
            .stage
            .stage
            .iter()
            .filter(|&&c| c >= 0)
            .map(|&c| db.get_card(c).map_or(0, |card| card.blade as i64))
            .sum();
        let blade_mods: i64 = p
            .stage
            .stage
            .iter()
            .filter(|&&c| c >= 0)
            .map(|&c| {
                gs.mods
                    .blade_modifiers
                    .get(&c)
                    .map_or(0, |e| e.total() as i64)
            })
            .sum();
        let score_mods: i64 = p
            .stage
            .stage
            .iter()
            .copied()
            .filter(|&c| c >= 0)
            .chain(p.live_card_zone.cards.iter().copied())
            .map(|c| gs.mods.get_score_modifier(c) as i64)
            .sum();
        let mut ability_uses: std::collections::BTreeMap<String, i64> = Default::default();
        for &sid in p.stage.stage.iter().filter(|&&c| c >= 0) {
            for ((cid, ab_idx, _seat), n) in &gs.turn_limited_abilities_used {
                if *cid == sid {
                    *ability_uses
                        .entry(format!("{}#{ab_idx}", no(sid)))
                        .or_default() += *n as i64;
                }
            }
        }
        json!({
            "hand": p.hand.cards.len(),
            "hand_nos": p.hand.cards.iter().map(|&c| no(c)).collect::<Vec<_>>(),
            "blade_printed": blade_printed,
            "blade_mods": blade_mods,
            "score_mods": score_mods,
            "energy_active": p.energy_zone.active_count(),
            "energy_total": p.energy_zone.cards.len(),
            "deck": p.main_deck.cards.len(),
            "waitroom": p.waitroom.cards.len(),
            "stage": [
                if p.stage.stage[0] < 0 { Value::Null } else { json!(no(p.stage.stage[0])) },
                if p.stage.stage[1] < 0 { Value::Null } else { json!(no(p.stage.stage[1])) },
                if p.stage.stage[2] < 0 { Value::Null } else { json!(no(p.stage.stage[2])) },
            ],
            "success": p.success_live_card_zone.cards.len(),
            "waited_slots": p
                .stage
                .stage
                .iter()
                .enumerate()
                .filter(|(_, &c)| {
                    c >= 0
                        && gs.mods.orientation_modifiers.get(&c).is_some_and(|o| {
                            o.as_str() == "wait"
                        })
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>(),
            "deployed": p
                .deployed_this_turn
                .iter()
                .map(|&c| no(c))
                .collect::<Vec<_>>(),
            "ability_uses": ability_uses,
            "printed_hearts": printed,
            "mod_hearts": mods_map,
            "yell_hearts": yell,
            "needs": needs,
        })
    };
    let perf_of = |pid: &str| -> Value {
        let Some(snap) = gs
            .performance_snapshots
            .iter()
            .rev()
            .find(|s| s.player_id == pid)
        else {
            return Value::Null;
        };
        json!({
            "lives": snap
                .lives
                .iter()
                .map(|l| json!({
                    "card_no": l.card_no.to_string(),
                    "score": l.score,
                    "passed": l.passed,
                    "filled": l.filled,
                    "required": l.required,
                }))
                .collect::<Vec<_>>(),
        })
    };
    json!({
        "phase": format!("{:?}", gs.current_phase),
        "turn": gs.turn_number,
        "p1": one(&gs.player1),
        "p2": one(&gs.player2),
        "perf": { "p1": perf_of("p1"), "p2": perf_of("p2") },
    })
}

/// Diagnostic (differential testing): translate, let the bot pick its
/// main-phase action, execute it in the Rust clone, and summarize the
/// resulting zones. Used to diff Rust-model outcomes against PHP
/// `applyAction` outcomes for the same payload.
pub fn outcome_summary(cache: &mut RoomCache, req: &BridgeRequest) -> Value {
    let kind = BotKind::parse(&req.bot);
    let me = req.seat_idx();
    let tr = match translate(cache, req) {
        Ok(t) => t,
        Err(e) => return json!({ "error": e }),
    };
    let before = zone_summary(&tr.gs, &tr.gs.card_database);
    let mut actions = generate_possible_actions(&tr.gs);
    actions.retain(|a| php_ability_still_legal(a, &tr, &req.state, &req.seat));
    if actions.is_empty() {
        return json!({ "error": "no actions", "before": before });
    }
    let action = bot_pick(&tr.gs, &actions, me, kind, Route::Action);
    let mut sim = tr.gs.clone();
    let exec = crate::game_setup::execute_action(&mut sim, &action);
    crate::game_setup::settle_single_player_state(&mut sim);
    // Drain pendings the activation raised (bot answers, mirroring the
    // arena loop) so the summary is post-ability, comparable to PHP's
    // applyAction result. Without this, mid-ability snapshots diverge
    // spuriously (discard/swap choices not yet applied in the clone).
    for _ in 0..8 {
        if !sim.has_pending_choice() {
            break;
        }
        let acts2 = generate_possible_actions(&sim);
        if acts2.is_empty() {
            break;
        }
        let actor = sim
            .get_pending_choice_player_id()
            .map(|pid| u8::from(pid != sim.player1.id.clone()))
            .unwrap_or_else(|| sim.active_player_index());
        let chosen = bot_pick(&sim, &acts2, actor, kind, Route::Action);
        if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(&mut sim);
    }
    let after = zone_summary(&sim, &sim.card_database);
    let (php_type, php_data) = match map_main_action(&action, &tr, &req.state, &req.seat, kind, me) {
        Ok((t, d)) => (t, d),
        Err(e) => (format!("unmapped:{e}"), Value::Null),
    };
    json!({
        "rust_action": format!("{:?}", action.action_type),
        "php_type": php_type,
        "php_data": php_data,
        "exec_error": exec.err(),
        "before": before,
        "after": after,
    })
}

/// Apply one recorded PHP prompt answer to a clone pending choice.
/// Returns false when the payload shape has no direct resume mapping
/// (caller falls back to bot choice for this pending).
fn apply_recorded_answer(
    sim: &mut GameState,
    actor: u8,
    data: &Value,
    tr: &Translated,
) -> bool {
    // Pending-specific mappings first: SelectAutoAbility resumes with a
    // single option index (the FIRST source to resolve — the rest follow
    // queue order), SelectLiveSuccess with an OPTION index (not the raw
    // live-zone index the generic card_id branch below would pass).
    if let Some(pending) = sim.get_pending_choice() {
        // Exclusive handling for the two single-index pendings: a recorded
        // answer that does not map here (e.g. a discard answer queued
        // behind this order re-prompt) must NOT fall through to the
        // generic branches below — indices resumes on SelectAutoAbility
        // silently promote option 0 and burn the answer (isolated in
        // replay: Karin discard consumed by the second order prompt,
        // grant lost).
        let is_special = matches!(
            pending,
            crate::ability::types::Choice::SelectAutoAbility { .. }
                | crate::ability::types::Choice::SelectLiveSuccess { .. }
        );
        if is_special {
            let first_inst = data
                .get("card_ids")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .or_else(|| data.get("card_id").and_then(Value::as_str));
            let Some(inst) = first_inst else { return false };
            let rid = {
                let p = sim.seat_player(actor);
                p.stage
                    .stage
                    .iter()
                    .copied()
                    .filter(|c| *c >= 0)
                    .chain(p.live_card_zone.cards.iter().copied())
                    .chain(p.hand.cards.iter().copied())
                    .chain(p.waitroom.cards.iter().copied())
                    .find(|r| tr.id_to_instance.get(r).map_or(false, |i| i == inst))
            };
            let Some(rid) = rid else { return false };
            return match &pending {
                crate::ability::types::Choice::SelectAutoAbility { options, .. } => {
                    match options.iter().position(|o| o.card_id == Some(rid)) {
                        Some(pos) => crate::turn::TurnEngine::resume_with_choice(
                            sim,
                            Some(pos as i16),
                            None,
                        )
                        .is_ok(),
                        None => false,
                    }
                }
                crate::ability::types::Choice::SelectLiveSuccess { options, .. } => {
                    let zone_idx = sim
                        .seat_player(actor)
                        .live_card_zone
                        .cards
                        .iter()
                        .position(|c| *c == rid);
                    match zone_idx
                        .and_then(|zi| options.iter().position(|o| o.card_index == zi))
                    {
                        Some(pos) => {
                            let sv: smallvec::SmallVec<[usize; 2]> =
                                smallvec::smallvec![pos];
                            crate::turn::TurnEngine::resume_with_choice(
                                sim,
                                None,
                                Some(sv),
                            )
                            .is_ok()
                        }
                        None => false,
                    }
                }
                _ => false,
            };
        }
    }
    // card_ids (order_sources etc.): indices into candidate lists that
    // mirror generate_pending_choice_actions (stage = raw slot index).
    if let Some(ids) = data.get("card_ids").and_then(Value::as_array) {
        let rid_of = |inst: &str| -> Option<i16> {
            let p = sim.seat_player(actor);
            p.hand
                .cards
                .iter()
                .copied()
                .chain(p.waitroom.cards.iter().copied())
                .chain(p.live_card_zone.cards.iter().copied())
                .chain(p.stage.stage.iter().copied().filter(|c| *c >= 0))
                .chain(sim.looked_at_cards.iter().copied())
                .find(|r| tr.id_to_instance.get(r).map_or(false, |i| i == inst))
        };
        let rids: Vec<i16> = ids
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|inst| rid_of(inst))
            .collect();
        if !rids.is_empty() && rids.len() == ids.len() {
            let zones: Vec<Vec<(usize, i16)>> = {
                let p = sim.seat_player(actor);
                vec![
                    p.stage
                        .stage
                        .iter()
                        .copied()
                        .enumerate()
                        .filter(|&(_, id)| id >= 0)
                        .collect(),
                    p.hand.cards.iter().copied().enumerate().collect(),
                    p.waitroom.cards.iter().copied().enumerate().collect(),
                    p.live_card_zone.cards.iter().copied().enumerate().collect(),
                    sim.looked_at_cards.iter().copied().enumerate().collect(),
                ]
            };
            for zone in &zones {
                if rids.iter().all(|rid| zone.iter().any(|(_, c)| c == rid)) {
                    let idxs: Vec<usize> = rids
                        .iter()
                        .filter_map(|rid| zone.iter().find(|(_, c)| c == rid).map(|(i, _)| *i))
                        .collect();
                    let sv: smallvec::SmallVec<[usize; 2]> = idxs.into_iter().collect();
                    if crate::turn::TurnEngine::resume_with_choice(sim, None, Some(sv)).is_ok() {
                        return true;
                    }
                }
            }
        }
        log::debug!("[llcg-replay] card_ids answer could not be applied");
        return false;
    }
    // discard_ids -> hand indices
    if let Some(ids) = data.get("discard_ids").and_then(Value::as_array) {
        let hand_now: Vec<i16> = sim.seat_player(actor).hand.cards.iter().copied().collect();
        let mut idxs: Vec<usize> = Vec::new();
        for idv in ids {
            let Some(inst) = idv.as_str() else { continue };
            if let Some(pos) = hand_now
                .iter()
                .position(|rid| tr.id_to_instance.get(rid).map_or(false, |i| i == inst))
            {
                idxs.push(pos);
                continue;
            }
            // Post-refresh deck order diverges by shuffle seed (PHP
            // shuffle() is unseeded), so the exact instance may be a
            // different physical copy in the clone hand. Copies of the
            // same print are gameplay-identical: fall back to card_no.
            let rev_rid = tr
                .id_to_instance
                .iter()
                .find(|(_, v)| v.as_str() == inst)
                .map(|(k, _)| *k);
            if let Some(rid0) = rev_rid {
                if let Some(card0) = sim.card_database.get_card(rid0) {
                    let no = card0.card_no.clone();
                    if let Some(pos) = hand_now.iter().position(|rid| {
                        sim.card_database
                            .get_card(*rid)
                            .map_or(false, |c| c.card_no == no)
                    }) {
                        log::debug!(
                            "[llcg-replay] discard fallback by card_no {no} for missing instance {inst}"
                        );
                        idxs.push(pos);
                    }
                }
            }
        }
        // Last resort (replay only): post-refresh shuffle divergence can
        // leave none of the recorded instances in the clone hand. Discard
        // any unchosen hand cards so counts/grants stay faithful; the
        // specific card identity is already diverged by shuffle seed.
        let want = ids.iter().filter_map(Value::as_str).count();
        while idxs.len() < want {
            let Some(pos) = (0..hand_now.len()).find(|i| !idxs.contains(i)) else {
                break;
            };
            log::debug!(
                "[llcg-replay] discard fallback: recorded instance absent post-refresh; discarding hand[{pos}] to keep counts faithful"
            );
            idxs.push(pos);
        }
        if idxs.is_empty() {
            log::debug!(
                "[llcg-replay] discard_ids {ids:?} not found in actor hand {:?}",
                hand_now
                    .iter()
                    .filter_map(|rid| tr.id_to_instance.get(rid))
                    .collect::<Vec<_>>()
            );
            return false;
        }
        log::debug!("[llcg-replay] discard_ids found idxs={idxs:?}");
        let sv: smallvec::SmallVec<[usize; 2]> = idxs.into_iter().collect();
        let ok = crate::turn::TurnEngine::resume_with_choice(sim, None, Some(sv)).is_ok();
        log::debug!("[llcg-replay] discard_ids resume ok={ok}");
        return ok;
    }
    // single card pick -> zone index search (hand, waitroom, live zone, stage under)
    if let Some(cid) = data.get("card_id").and_then(Value::as_str) {
        let rid = {
            let p = sim.seat_player(actor);
            p.hand
                .cards
                .iter()
                .copied()
                .chain(p.waitroom.cards.iter().copied())
                .chain(p.live_card_zone.cards.iter().copied())
                .find(|r| tr.id_to_instance.get(r).map_or(false, |i| i == cid))
        };
        if let Some(rid) = rid {
            let zones: Vec<Vec<i16>> = {
                let p = sim.seat_player(actor);
                vec![
                    p.hand.cards.iter().copied().collect(),
                    p.waitroom.cards.iter().copied().collect(),
                    p.live_card_zone.cards.iter().copied().collect(),
                ]
            };
            for zone in &zones {
                if let Some(pos) = zone.iter().position(|c| *c == rid) {
                    let sv: smallvec::SmallVec<[usize; 2]> = smallvec::smallvec![pos];
                    if crate::turn::TurnEngine::resume_with_choice(sim, None, Some(sv)).is_ok() {
                        return true;
                    }
                    return false;
                }
            }
            // Stage-target picks resume via card_id option index in
            // SelectTarget generation; try raw card_id form.
            return crate::turn::TurnEngine::resume_with_choice(sim, Some(rid), None).is_ok();
        }
        return false;
    }
    // choice strings: yes/no pair convention (1/0), slots by index,
    // top/bottom likewise (1/0), skip = 0.
    if let Some(choice) = data.get("choice").and_then(Value::as_str) {
        let v: i16 = match choice {
            "yes" | "top" => 1,
            "left" => 0,
            "center" => 1,
            "right" => 2,
            _ => 0,
        };
        return crate::turn::TurnEngine::resume_with_choice(sim, Some(v), None).is_ok();
    }
    if let Some(slot) = data.get("slot").and_then(Value::as_str) {
        let v: i16 = match slot {
            "left" => 0,
            "center" => 1,
            "right" => 2,
            _ => return false,
        };
        return crate::turn::TurnEngine::resume_with_choice(sim, Some(v), None).is_ok();
    }
    false
}

/// Differential replay: translate the initial filtered state once,
/// then execute a recorded Rust-action sequence step by step in the
/// clone (pending choices answered by the seat's bot), returning a
/// zone summary after every step. First step with no matching
/// generated action is reported as the divergence point.
/// Replay-only: force clone zones to the recorded PHP zones (by PHP
/// instance id) at a main boundary. See the call site in replay_rust.
fn sync_zones(
    gs: &mut GameState,
    zs: &Value,
    inst_to_id: &std::collections::HashMap<String, i16>,
) {
    let ids = |v: Option<&Value>| -> Vec<i16> {
        v.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().and_then(|s| inst_to_id.get(s)).copied())
                    .collect()
            })
            .unwrap_or_default()
    };
    // Turn + deployed_this_turn are frame-derivable (entered_turn on
    // stage members) and feed cost/restriction condition evaluation;
    // sync them so intra-window drift in counters does not leak into
    // the next main generation. Per-instance cost mods are NOT
    // frame-carried (see APPROACH replay residuals) and stay simulated.
    let turn_val = zs.get("turn").and_then(Value::as_i64);
    if let Some(t) = turn_val {
        gs.turn_number = t.clamp(0, 255) as u8;
    }
    // Attacker identity: active_player() derives from is_first_attacker
    // + current_turn_phase; intra-window settle crossing can desync
    // the half-turn (observed: clone generating the WRONG seat's plays
    // at a main boundary with zones otherwise exact). Both are
    // frame-derivable: first_player + phase string at the boundary.
    if let Some(fp) = zs.get("first_player").and_then(Value::as_str) {
        let p1_first = fp == "p1";
        gs.player1.is_first_attacker = p1_first;
        gs.player2.is_first_attacker = !p1_first;
    }
    match zs.get("phase").and_then(Value::as_str) {
        Some("main_first") | Some("active_first") => {
            gs.current_turn_phase = crate::core::types::TurnPhase::FirstAttackerNormal;
        }
        Some("main_second") | Some("active_second") => {
            gs.current_turn_phase = crate::core::types::TurnPhase::SecondAttackerNormal;
        }
        _ => {}
    }
    let mut orient: Vec<(i16, bool)> = Vec::new();
    for (player, pid) in [(&mut gs.player1, "p1"), (&mut gs.player2, "p2")] {
        let Some(z) = zs.get(pid) else { continue };
        player.hand.replace_cards(ids(z.get("hand")).into_iter().collect());
        player.main_deck.replace_cards(ids(z.get("deck")).into_iter().collect());
        player.waitroom.replace_cards(ids(z.get("wr")).into_iter().collect());
        player
            .success_live_card_zone
            .replace_cards(ids(z.get("succ")).into_iter().collect());
        player
            .live_card_zone
            .replace_cards(ids(z.get("live")).into_iter().collect());
        if let Some(energy) = z.get("energy").and_then(Value::as_array) {
            // Clone convention: active energy is a prefix of cards.
            let mut act: Vec<i16> = Vec::new();
            let mut wait: Vec<i16> = Vec::new();
            for e in energy {
                let Some(sid) = e
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|s| inst_to_id.get(s))
                    .copied()
                else {
                    continue;
                };
                if e.get("active").and_then(Value::as_bool).unwrap_or(false) {
                    act.push(sid);
                } else {
                    wait.push(sid);
                }
            }
            player
                .energy_zone
                .replace_cards(act.len() as u8, act.into_iter().chain(wait));
        }
        if let Some(stage) = z.get("stage").and_then(Value::as_object) {
            let mut deployed: Vec<i16> = Vec::new();
            for (slot, idx) in [("left", 0usize), ("center", 1), ("right", 2)] {
                let cell = stage.get(slot);
                let (inst, active, entered) = match cell {
                    Some(Value::Object(o)) => (
                        o.get("id").and_then(Value::as_str),
                        o.get("active").and_then(Value::as_bool).unwrap_or(true),
                        o.get("entered_turn").and_then(Value::as_i64),
                    ),
                    _ => (cell.and_then(Value::as_str), true, None),
                };
                let sid = inst
                    .and_then(|s| inst_to_id.get(s))
                    .copied()
                    .unwrap_or(-1);
                player.stage.set_slot(idx, sid);
                if sid >= 0 {
                    orient.push((sid, active));
                    if entered.is_some() && entered == turn_val {
                        deployed.push(sid);
                    }
                }
            }
            if turn_val.is_some() {
                player.deployed_this_turn = deployed.into_iter().collect();
            }
        }
    }
    for (sid, active) in orient {
        if active {
            gs.mods.orientation_modifiers.remove(&sid);
        } else {
            gs.mods
                .orientation_modifiers
                .insert(sid, crate::core::game_modifiers::CardOrientation::Wait);
        }
    }
    // Per-instance cost mods are not frame-carried; clone intra-window
    // resolution can leave a stale set/additive entry on a hand card
    // that PHP never applied (observed: muse step-18 play priced out
    // of generation entirely). Clear cost mods for synced hand cards
    // at the boundary; constant-pass mods re-derive on the next settle.
    let mut hand_ids: Vec<i16> = Vec::new();
    for (player, pid) in [(&gs.player1, "p1"), (&gs.player2, "p2")] {
        if let Some(z) = zs.get(pid) {
            hand_ids.extend(ids(z.get("hand")));
        }
        let _ = player;
    }
    for cid in hand_ids {
        gs.mods.cost_modifiers.remove(&cid);
    }
}

pub fn replay_rust(
    cache: &mut RoomCache,
    state: &Value,
    seat: &str,
    seed: u64,
    bots: (String, String),
    actions: &[Value],
    our_main: &[String],
    our_energy: &[String],
    opp_main: Option<&[String]>,
    opp_energy: Option<&[String]>,
) -> Value {
    let req = BridgeRequest {
        room_id: "replay".to_string(),
        seat: seat.to_string(),
        bot: bots.0.clone(),
        seed,
        state: state.clone(),
        our_main: our_main.to_vec(),
        our_energy: our_energy.to_vec(),
        opp_main: opp_main.map(|v| v.to_vec()),
        opp_energy: opp_energy.map(|v| v.to_vec()),
        // Diagnostic replay: exact deck order (live play shuffles).
        open_deck_order: true,
        feedback: None,
    };
    let tr = match translate(cache, &req) {
        Ok(t) => t,
        Err(e) => return json!({ "error": e }),
    };
    let mut sim = tr.gs.clone();
    let db = sim.card_database.clone();
    // Step performances in PHP ack order (yell park before success);
    // cleared on every exit path below (single return at the end).
    // Stage 1 (yell park) measured best for trace alignment; stage 2
    // (drain park) + ack stepping overshot resim cadence (succ 5->51).
    crate::turn::TurnEngine::set_replay_park_performance(1);
    let mut steps: Vec<Value> = Vec::new();
    let mut diverged_at: Option<usize> = None;
    // Drive automatic phases until user input (arena-loop mirror).
    macro_rules! drive_automatic {
        () => {
            for _ in 0..16 {
                crate::turn::TurnEngine::check_victory_condition(&mut sim);
                let before = sim.current_phase;
                crate::game_setup::settle_single_player_state(&mut sim);
                if sim.has_pending_choice()
                    || sim.pending_performance.is_some()
                    || !crate::game_setup::is_automatic_phase(&sim)
                {
                    break;
                }
                if sim.current_phase == before {
                    crate::turn::TurnEngine::advance_phase(&mut sim);
                }
            }
        };
    }
    // Recorded prompt answers (FIFO): clone pendings consume these
    // first so replay stays faithful to the live game's choices.
    let mut recorded_answers: std::collections::VecDeque<(String, Value)> = actions
        .iter()
        .filter(|r| r.get("php_type").and_then(Value::as_str) == Some("resolve_prompt"))
        .map(|r| {
            (
                r.get("seat").and_then(Value::as_str).unwrap_or("p1").to_string(),
                r.get("data").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    macro_rules! drain_pending {
        () => {
            let mut guard = 0;
            while sim.has_pending_choice() && guard < 8 {
                guard += 1;
                let actor = sim
                    .get_pending_choice_player_id()
                    .map(|pid| u8::from(pid != sim.player1.id.clone()))
                    .unwrap_or_else(|| sim.active_player_index());
                let actor_pid = if actor == 0 { "p1" } else { "p2" };
                // Full-fidelity: feed the recorded answer for this seat.
                // Pop-on-attempt keeps the FIFO aligned with the clone's
                // pending sequence even when a mapping is missing (the
                // bot fallback answers that pending, later answers stay
                // aligned with their intended pendings).
                let mut applied = false;
                if let Some((seat0, data0)) = recorded_answers.front() {
                    if seat0 == actor_pid {
                        // Peek gate for order re-prompts: the clone offers
                        // SelectAutoAbility again for the REMAINING entries
                        // after each promotion, while PHP orders once. A
                        // following discard/pay answer must stay queued for
                        // its own pending instead of being burned here.
                        let is_auto_order = sim.get_pending_choice().is_some_and(|c| {
                            matches!(c, crate::ability::types::Choice::SelectAutoAbility { .. })
                        });
                        let lacks_pick_keys = data0.get("card_ids").is_none()
                            && data0.get("card_id").is_none();
                        if is_auto_order && lacks_pick_keys {
                            log::debug!(
                                "[llcg-replay] holding recorded answer behind SelectAutoAbility re-prompt"
                            );
                        } else {
                            let data0 = data0.clone();
                            recorded_answers.pop_front();
                            applied = apply_recorded_answer(&mut sim, actor, &data0, &tr);
                        }
                    }
                }
                if applied {
                    crate::game_setup::settle_single_player_state(&mut sim);
                    continue;
                }
                let acts2 = generate_possible_actions(&sim);
                if acts2.is_empty() {
                    break;
                }
                let kind = BotKind::parse(if actor == 0 { &bots.0 } else { &bots.1 });
                let chosen = bot_pick(&sim, &acts2, actor, kind, Route::Action);
                if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
                    break;
                }
                crate::game_setup::settle_single_player_state(&mut sim);
            }
        };
    }
    // PHP instance -> sim id reverse map for deck-order sync hints.
    let inst_to_id: std::collections::HashMap<String, i16> = tr
        .id_to_instance
        .iter()
        .map(|(id, inst)| (inst.clone(), *id))
        .collect();
    let mut main_step = 0usize;
    let mut last_main_step: Option<usize> = None;
    let mut trace: Vec<Value> = Vec::new();
    for (rec_idx, rec) in actions.iter().enumerate() {
        // Deck-order sync (replay-only): PHP shuffles (mulligan returns,
        // deck refresh) are unrecorded outcomes, so clone draws after
        // them otherwise drift from the recorded game at the first
        // shuffle. A record may carry deck_order {pid: [instance_id...]}
        // = cards drawn by this action (in order) ++ post-action deck;
        // reorder the clone deck to it before driving this record so
        // every draw in this record's processing matches the recording.
        // Hand/other zones are never synced — decisions stay simulated.
        if let Some(order) = rec.get("deck_order") {
            for (player, pid) in [(&mut sim.player1, "p1"), (&mut sim.player2, "p2")] {
                if let Some(list) = order.get(pid).and_then(Value::as_array) {
                    let deck = &mut player.main_deck.cards;
                    let old: Vec<i16> = deck.iter().copied().collect();
                    let oldset: std::collections::HashSet<i16> = old.iter().copied().collect();
                    let mut newv: Vec<i16> = Vec::with_capacity(old.len());
                    let mut used: std::collections::HashSet<i16> = Default::default();
                    for v in list {
                        if let Some(sid) = v.as_str().and_then(|s| inst_to_id.get(s)) {
                            if oldset.contains(sid) && used.insert(*sid) {
                                newv.push(*sid);
                            }
                        }
                    }
                    for id in old {
                        if !used.contains(&id) {
                            newv.push(id);
                        }
                    }
                    *deck = newv.into_iter().collect();
                }
            }
        }
        drive_automatic!();
        drain_pending!();
        // Non-main recorded actions: live-set bulk ops execute via the
        // generated confirm (selections preset from the recorded ids);
        // everything else (acks, prompt answers) is already reflected
        // by drive_automatic/drain_pending above.
        let php_type = rec.get("php_type").and_then(Value::as_str).unwrap_or("");
        if php_type == "set_live_cards" || php_type == "end_live_set" {
            let seat_pid = rec.get("seat").and_then(Value::as_str).unwrap_or("p1");
            let _me = u8::from(seat_pid == "p2");
            if php_type == "set_live_cards" {
                // Execute per-card selects (each draws in the Rust
                // model, mirroring PHP's draw-per-placed-card) instead
                // of presetting selections + Confirm only.
                if let Some(ids) = rec.get("data").and_then(|d| d.get("card_ids")).and_then(Value::as_array) {
                    for idv in ids {
                        let Some(inst) = idv.as_str() else { continue };
                        let gen = generate_possible_actions(&sim);
                        let Some(sel) = gen
                            .iter()
                            .find(|a| {
                                a.action_type == ActionType::SelectLiveCard
                                    && a.parameters
                                        .as_ref()
                                        .and_then(|p| p.card_id)
                                        .and_then(|rid| tr.id_to_instance.get(&rid))
                                        .map_or(false, |i| i == inst)
                            })
                            .cloned()
                        else {
                            continue;
                        };
                        let _ = crate::game_setup::execute_action(&mut sim, &sel);
                        crate::game_setup::settle_single_player_state(&mut sim);
                    }
                }
            }
            // PHP splits placement (set_live_cards, draws per card) from
            // locking (end_live_set): mirror that split — selects now,
            // confirm only on end_live_set. (Early-confirm experiment
            // measured worse: 9 vs 21 matched main steps, reverted.)
            if php_type == "end_live_set" {
                let gen = generate_possible_actions(&sim);
                log::debug!(
                    "[llcg-replay] end_live seat={seat_pid} phase={:?} gen={:?} selected={:?}",
                    sim.current_phase,
                    gen.iter().map(|a| a.action_type).collect::<Vec<_>>(),
                    sim.live_card_selected_indices
                );
                if let Some(confirm) = gen
                    .iter()
                    .find(|a| a.action_type == ActionType::ConfirmLiveCardSet)
                    .cloned()
                {
                    let r = crate::game_setup::execute_action(&mut sim, &confirm);
                    log::debug!("[llcg-replay] confirm exec -> {r:?} phase_after={:?}", sim.current_phase);
                    drive_automatic!();
                    drain_pending!();
                }
            }
            trace.push(json!({ "idx": rec_idx, "summary": zone_summary(&sim, &db) }));
            continue;
        }
        if rec.get("rust_action").and_then(Value::as_str).is_none() {
            trace.push(json!({ "idx": rec_idx, "summary": zone_summary(&sim, &db) }));
            continue;
        }
        let step_idx = main_step;
        main_step += 1;
        // Boundary-fill previous main step's summary now (all intervening
        // non-main records have been driven through by this point).
        // Catch-up parked performances BEFORE boundary-fill/zone-sync:
        // zone sync flips turn_phase to Normal, which would violate
        // phase_invariant while still parked mid-performance. Resuming
        // can raise fresh pending choices (8.3.14 autos) — drain those
        // (recorded answers first) between resume steps so generation
        // below sees a main-phase action set, not choice actions.
        loop {
            if sim.has_pending_choice() {
                drain_pending!();
                continue;
            }
            if sim.pending_performance.is_some() {
                crate::turn::TurnEngine::advance_phase(&mut sim);
                crate::game_setup::settle_single_player_state(&mut sim);
                continue;
            }
            break;
        }
        if let Some(li) = last_main_step.take() {
            steps[li]["summary"] = zone_summary(&sim, &db);
        }
        // Zone sync (replay-only, main boundaries): the summary above is
        // already recorded, so any drift stays counted; now restore the
        // clone zones to the recorded PHP zones so the next main
        // decision generates from the true state (exact deck order makes
        // intra-window draws identical until the next shuffle).
        if let Some(zs) = rec.get("zone_sync") {
            sync_zones(&mut sim, zs, &inst_to_id);
        }
        crate::game_setup::settle_single_player_state(&mut sim);
        let want_type = rec.get("rust_action").and_then(Value::as_str).unwrap_or("");
        let want_card_no = rec.get("card_no").and_then(Value::as_str);
        let want_ability = rec.get("ability_index").and_then(Value::as_u64);
        let want_stage = rec.get("stage_area").and_then(Value::as_str);
        let gen = generate_possible_actions(&sim);
        let matched = gen.iter().find(|a| {
            if format!("{:?}", a.action_type) != want_type {
                return false;
            }
            let p = a.parameters.as_ref();
            if let Some(want_no) = want_card_no {
                let got_no = p
                    .and_then(|x| x.card_no.clone())
                    .or_else(|| {
                        p.and_then(|x| x.card_id)
                            .and_then(|id| db.get_card(id))
                            .map(|c| c.card_no.to_string())
                    });
                if got_no.as_deref() != Some(want_no) {
                    return false;
                }
            }
            if let Some(want_ab) = want_ability {
                if p.and_then(|x| x.ability_index) != Some(want_ab as usize) {
                    return false;
                }
            }
            if let Some(want_st) = want_stage {
                if p.and_then(|x| x.stage_area.as_deref()) != Some(want_st) {
                    return false;
                }
            }
            // Baton shape must match the recording: a double-baton
            // generated variant must not satisfy a single-baton record.
            let want_baton = rec
                .get("use_baton_touch")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let got_baton = p.and_then(|x| x.use_baton_touch).unwrap_or(false);
            let is_double = p
                .and_then(|x| x.double_baton_pairs.as_ref())
                .map_or(false, |pairs| !pairs.is_empty());
            if want_baton && is_double {
                return false;
            }
            if got_baton != want_baton && p.and_then(|x| x.card_id).is_some() {
                // Non-baton records must not match baton variants either.
                if !want_baton && got_baton {
                    return false;
                }
            }
            true
        });
        let Some(action) = matched.cloned() else {
            log::debug!(
                "[llcg-replay] NO MATCH step={} want_type={} want_card_no={:?} gen={:?}",
                step_idx,
                want_type,
                want_card_no,
                gen.iter()
                    .map(|a| {
                        let p = a.parameters.as_ref();
                        let cno = p
                            .and_then(|x| x.card_no.clone())
                            .or_else(|| {
                                p.and_then(|x| x.card_id)
                                    .and_then(|id| db.get_card(id))
                                    .map(|c| c.card_no.to_string())
                            })
                            .unwrap_or_else(|| "?".to_string());
                        format!(
                            "{:?}#{cno}@{:?}bt={:?}",
                            a.action_type,
                            p.and_then(|x| x.stage_area.as_deref()),
                            p.and_then(|x| x.use_baton_touch)
                        )
                    })
                    .collect::<Vec<_>>()
            );
            diverged_at = Some(step_idx);
            steps.push(json!({
                "step": step_idx,
                "want": rec,
                "generated": gen.iter().map(|a| format!("{:?}", a.action_type)).collect::<Vec<_>>(),
                "summary": zone_summary(&sim, &db),
                "diverged": true,
            }));
            trace.push(json!({ "idx": rec_idx, "summary": zone_summary(&sim, &db) }));
            break;
        };
        let exec = crate::game_setup::execute_action(&mut sim, &action);
        // Mirror the arena loop: drive automatic phases (Active/Energy/
        // Draw at turn boundaries) until user input is required again.
        for _ in 0..16 {
            crate::turn::TurnEngine::check_victory_condition(&mut sim);
            let before = sim.current_phase;
            crate::game_setup::settle_single_player_state(&mut sim);
            if sim.has_pending_choice()
                || sim.pending_performance.is_some()
                || !crate::game_setup::is_automatic_phase(&sim)
            {
                break;
            }
            if sim.current_phase == before {
                crate::turn::TurnEngine::advance_phase(&mut sim);
            }
        }
        // Answer any pending choices the Rust model raises (recorded
        // answers first, then the seat's bot — mirrors the arena loop).
        drain_pending!();
        trace.push(json!({ "idx": rec_idx, "summary": zone_summary(&sim, &db) }));
        steps.push(json!({
            "step": step_idx,
            "want": rec,
            "exec_error": exec.err(),
            "summary": Value::Null,
        }));
        last_main_step = Some(steps.len() - 1);
    }
    // Complete any parked performance for the terminal summary.
    crate::turn::TurnEngine::set_replay_park_performance(0);
    // Final settle: determination re-entry after the last recorded
    // success-choice answer (loser sweep, modifier reverts) happens on
    // the next settle, which the record loop would have run at the top
    // of a following record — there is none, so run it here.
    drive_automatic!();
    drain_pending!();
    // Fill the final main step's summary at the true boundary (after
    // trailing non-main records have been driven through).
    if let Some(li) = last_main_step {
        steps[li]["summary"] = zone_summary(&sim, &db);
    }
    crate::turn::TurnEngine::set_replay_park_performance(0);
    json!({ "steps": steps, "diverged_at": diverged_at, "trace": trace })
}

fn minimal_gs(cache: &mut RoomCache, req: &BridgeRequest) -> Result<GameState, String> {
    // Coin-flip election needs only a GameState shell; reuse translate()
    // (state is in coin_flip phase there, zones are already dealt).
    Ok(translate(cache, req)?.gs)
}

fn dummy_action(at: ActionType, desc: &str) -> crate::game_setup::Action {
    crate::game_setup::Action {
        description: desc.into(),
        description_ja: None,
        action_type: at,
        parameters: None,
        selected: None,
    }
}

/// PHP signature of a Rust action (for feedback exclusion): (type, instance, slot).
fn rust_signature(
    a: &crate::game_setup::Action,
    tr: &Translated,
) -> (String, Option<String>, Option<String>) {
    let php_type = match a.action_type {
        ActionType::PlayMemberToStage => "play_member",
        ActionType::UseAbility => "activate_ability",
        ActionType::Pass | ActionType::PassRemaining | ActionType::DrawCard => "end_main",
        other => return (format!("{other:?}"), None, None),
    }
    .to_string();
    let p = a.parameters.as_ref();
    let inst = p
        .and_then(|x| x.card_id)
        .and_then(|id| tr.id_to_instance.get(&id).cloned());
    let slot = p.and_then(|x| x.stage_area.clone());
    (php_type, inst, slot)
}

fn rust_trigger_category(ability: &crate::card::Ability) -> &'static str {
    let t = ability.triggers.as_deref().unwrap_or("");
    if t.contains("ライブ開始") {
        "live_start"
    } else if t.contains("ライブ成功") {
        "live_success"
    } else if t.contains("起動") {
        "activated"
    } else if t.contains("登場") {
        "on_enter"
    } else if t.contains("常時") {
        "continuous"
    } else if t.contains("自動") {
        "auto"
    } else {
        "other"
    }
}

fn php_trigger_category(ability: &Value) -> &'static str {
    match s(ability, "trigger") {
        Some("activated") | Some("activate") => "activated",
        Some("auto") => "auto",
        Some("on_enter") => "on_enter",
        Some("live_start") => "live_start",
        Some("live_success") => "live_success",
        Some("continuous") | Some("always") => "continuous",
        _ => "other",
    }
}

/// Map a Rust ability index to the PHP `abilities[]` index for the same
/// ability. The two engines order a card's abilities differently
/// (e.g. PL!SP-sd2-002-SD2: Rust [auto, activated], PHP [activated,
/// auto]) — sending the Rust index verbatim makes PHP reject valid
/// activations ("Not an activated ability") or gate the wrong ability.
/// Matching is by trigger category, stable within a category.
fn php_mapped_index(
    state: &Value,
    seat_pid: &str,
    instance_id: &str,
    rust_idx: usize,
    db: &CardDatabase,
    rust_card_id: i16,
) -> usize {
    let Some(member) = find_php_member(state, seat_pid, instance_id) else {
        return rust_idx;
    };
    let Some(php_abs) = member.get("abilities").and_then(Value::as_array) else {
        return rust_idx;
    };
    let Some(card) = db.get_card(rust_card_id) else {
        return rust_idx;
    };
    let Some(rust_ability) = card.abilities.get(rust_idx) else {
        return rust_idx;
    };
    let cat = rust_trigger_category(&rust_ability.resolve());
    if cat == "other" {
        return rust_idx;
    }
    let rank = card.abilities[..rust_idx]
        .iter()
        .filter(|a| rust_trigger_category(&a.resolve()) == cat)
        .count();
    let cands: Vec<usize> = php_abs
        .iter()
        .enumerate()
        .filter(|(_, a)| php_trigger_category(a) == cat)
        .map(|(i, _)| i)
        .collect();
    cands.get(rank).copied().unwrap_or(rust_idx)
}

/// Find the PHP ability dict for (instance, PHP ability_index) in our stage/hand.
fn find_php_ability(
    state: &Value,
    seat_pid: &str,
    instance_id: &str,
    ability_index: usize,
) -> Option<Value> {
    let pl = state.get("players")?.get(seat_pid)?;
    let mut dicts: Vec<&Value> = Vec::new();
    if let Some(stage) = pl.get("stage").and_then(Value::as_object) {
        dicts.extend(stage.values().filter(|v| !v.is_null()));
    }
    if let Some(hand) = pl.get("hand").and_then(Value::as_array) {
        dicts.extend(hand.iter());
    }
    for d in dicts {
        if s(d, "instance_id") == Some(instance_id) {
            return d
                .get("abilities")
                .and_then(Value::as_array)
                .and_then(|a| a.get(ability_index))
                .cloned();
        }
    }
    None
}

/// PHP-side per-turn use count for (member dict, ability index):
/// `abilities_used` keys (incl. inherit: tails) + `_auto_uses_<idx>`.
fn php_ability_use_count(member: &Value, ability_index: usize) -> i64 {
    let mut n: i64 = 0;
    if let Some(used) = member.get("abilities_used").and_then(Value::as_object) {
        for key in used.keys() {
            if let Some((_, tail)) = key.rsplit_once(':') {
                if tail.parse::<usize>().ok() == Some(ability_index) {
                    n += 1;
                }
            }
        }
    }
    if let Some(v) = member
        .get(format!("_auto_uses_{ability_index}").as_str())
        .and_then(Value::as_i64)
    {
        n += v;
    }
    n
}

/// Find the PHP member dict (stage or hand) for an instance_id.
fn find_php_member<'a>(state: &'a Value, seat_pid: &str, instance_id: &str) -> Option<&'a Value> {
    let pl = state.get("players")?.get(seat_pid)?;
    if let Some(stage) = pl.get("stage").and_then(Value::as_object) {
        for cell in stage.values() {
            if !cell.is_null() && s(cell, "instance_id") == Some(instance_id) {
                return Some(cell);
            }
        }
    }
    arr(pl, "hand")
        .iter()
        .find(|c| s(c, "instance_id") == Some(instance_id))
}

/// Tier-3 gate: false only when the PHP dict proves the activation
/// illegal (spent once-per-turn / max-uses, unpayable discard, unmet
/// success-score gate). Unknown dicts pass (Rust-only abilities).
fn php_ability_still_legal(
    action: &crate::game_setup::Action,
    tr: &Translated,
    state: &Value,
    seat_pid: &str,
) -> bool {
    if action.action_type != ActionType::UseAbility {
        return true;
    }
    let Some(p) = action.parameters.as_ref() else {
        return true;
    };
    let Some(rust_id) = p.card_id else { return true };
    let Some(inst) = tr.id_to_instance.get(&rust_id) else {
        return true;
    };
    let ability_index = p.ability_index.unwrap_or(0);
    let Some(member) = find_php_member(state, seat_pid, inst) else {
        return true;
    };
    let php_idx = php_mapped_index(
        state,
        seat_pid,
        inst,
        ability_index,
        &tr.gs.card_database,
        rust_id,
    );
    let Some(ability) = find_php_ability(state, seat_pid, inst, php_idx) else {
        return true;
    };
    let used = php_ability_use_count(member, php_idx);
    let once = ability
        .get("once_per_turn")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if once && used > 0 {
        return false;
    }
    let max_uses = ability
        .get("max_uses_per_turn")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if max_uses > 0 && used >= max_uses {
        return false;
    }
    // Energy-cost gate (activated abilities only — `cost` on other
    // triggers is a printed-cost condition, not an energy payment).
    let trigger = s(&ability, "trigger").unwrap_or("");
    if trigger == "activated" || trigger.starts_with("activated_") {
        let ecost = ability
            .get("energy_cost")
            .and_then(Value::as_i64)
            .or_else(|| ability.get("cost").and_then(Value::as_i64))
            .unwrap_or(0);
        if ecost > 0 {
            let active = state
                .get("players")
                .and_then(|ps| ps.get(seat_pid))
                .map(|pl| {
                    arr(pl, "energy_zone")
                        .iter()
                        .filter(|c| c.get("active").and_then(Value::as_bool).unwrap_or(true))
                        .count() as i64
                })
                .unwrap_or(0);
            if ecost > active {
                return false;
            }
        }
    }
    let hand_n = state
        .get("players")
        .and_then(|ps| ps.get(seat_pid))
        .and_then(|pl| pl.get("hand"))
        .and_then(Value::as_array)
        .map_or(0, |a| a.len());
    let need = ability
        .get("discard")
        .and_then(Value::as_i64)
        .or_else(|| ability.get("exact_total").and_then(Value::as_i64))
        .unwrap_or(0);
    if need > hand_n as i64 {
        return false;
    }
    if let Some(min_sum) = ability.get("min_success_score_sum").and_then(Value::as_i64) {
        let sum: i64 = state
            .get("players")
            .and_then(|ps| ps.get(seat_pid))
            .map(|pl| {
                arr(pl, "success_lives")
                    .iter()
                    .map(|c| i64_of(c, "score"))
                    .sum()
            })
            .unwrap_or(0);
        if sum < min_sum {
            return false;
        }
    }
    true
}

/// Tier-4 genuine simulation for live-start target prompts
/// (`pick_member_grant_hearts`, `blade_per_discarded_pick_member`):
/// fire the clone's live-start trigger scan (the Rust-native path
/// that enqueues this source's ability — the Main-phase UseAbility
/// path rejects live-start triggers), settle, and let the bot
/// answer pendings natively (discard choices first, then the
/// target choice) until its chosen stage target lands in the prompt
/// candidate set. Returns that PHP instance_id, or None (caller
/// falls back to the dict-ranked adapter).
fn simulate_live_start_target(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    prompt: &Value,
    candidates: &[Value],
    debut: bool,
) -> Option<String> {
    let tr = match translate(cache, req) {
        Ok(t) => t,
        Err(e) => {
            log::debug!("[llcg-livesim] translate failed: {e}");
            return None;
        }
    };
    let me = req.seat_idx();
    let kind = BotKind::parse(&req.bot);
    let rev: std::collections::HashMap<&str, i16> = tr
        .id_to_instance
        .iter()
        .map(|(k, v)| (v.as_str(), *k))
        .collect();
    // Source gate is optional: some prompts (e.g.
    // on_enter_blade_self_and_pick_group) carry no source_id; the
    // player-wide scan still fires the ability. Debut mode needs the
    // source rid for its card_no lookup.
    let src_rid = s(prompt, "source_id").and_then(|i| rev.get(i).copied());
    let cand_set: std::collections::HashSet<&str> = candidates
        .iter()
        .filter_map(|c| s(c, "instance_id"))
        .collect();
    log::debug!(
        "[llcg-livesim] src_rid={src_rid:?} candidates={}",
        cand_set.len()
    );
    let mut sim = tr.gs.clone();
    let pid = sim.seat_player(me).id.clone().to_string();
    if debut {
        let src_rid = src_rid?;
        let card_no = tr
            .gs
            .card_database
            .get_card(src_rid)
            .map(|c| c.card_no.to_string())?;
        crate::turn::TurnEngine::trigger_debut_abilities(
            &mut sim,
            &pid,
            &card_no,
            0,
            false,
            Some(src_rid),
        );
        // Debut scan only enqueues; process the queue to its pending choice.
        sim.process_pending_auto_abilities(&pid);
    } else {
        crate::turn::TurnEngine::trigger_live_start_abilities(&mut sim, &pid);
    }
    crate::game_setup::settle_single_player_state(&mut sim);
    log::debug!(
        "[llcg-livesim] after scan+settle pending={} choice={:?} queue={}",
        sim.has_pending_choice(),
        sim.get_pending_choice(),
        sim.ability_queue.len()
    );

    for step_i in 0..8 {
        if !sim.has_pending_choice() {
            break;
        }
        let acts = generate_possible_actions(&sim);
        if acts.is_empty() {
            break;
        }
        let chosen = bot_pick(&sim, &acts, me, kind, Route::Action);
        log::debug!(
            "[llcg-livesim] step={step_i} pending={:?} acts={} chosen={:?} params={:?}",
            sim.get_pending_choice(),
            acts.len(),
            chosen.action_type,
            chosen.parameters
        );
        if let Some(cid) = chosen.parameters.as_ref().and_then(|p| p.card_id) {
            if let Some(inst) = tr.id_to_instance.get(&cid) {
                if cand_set.contains(inst.as_str()) {
                    return Some(inst.clone());
                }
            }
        }
        if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(&mut sim);
    }
    None
}

/// Tier-4 genuine simulation for trigger-order prompts
/// (`live_start_order_sources`, `live_success_order_sources`):
/// fire the clone's trigger scan, then let the bot order the
/// simultaneous triggers natively (`SelectAutoAbility` picks,
/// re-prompted per pick) and map the resulting source order back
/// to PHP instance_ids. Missing candidates are appended in prompt
/// order so the result is always a full permutation.
fn simulate_order_sources(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    prompt: &Value,
    candidates: &[Value],
) -> Option<Vec<String>> {
    let tr = match translate(cache, req) {
        Ok(t) => t,
        Err(e) => {
            log::debug!("[llcg-ordersim] translate failed: {e}");
            return None;
        }
    };
    let me = req.seat_idx();
    let kind = BotKind::parse(&req.bot);
    let cand_ids: Vec<String> = candidates
        .iter()
        .filter_map(|c| s(c, "instance_id").map(str::to_string))
        .collect();
    let cand_set: std::collections::HashSet<&str> =
        cand_ids.iter().map(|s| s.as_str()).collect();
    let mut sim = tr.gs.clone();
    let pid = sim.seat_player(me).id.clone().to_string();
    if s(prompt, "type") == Some("live_success_order_sources") {
        crate::turn::TurnEngine::trigger_live_success_abilities(&mut sim, &pid);
    } else {
        crate::turn::TurnEngine::trigger_live_start_abilities(&mut sim, &pid);
    }
    crate::game_setup::settle_single_player_state(&mut sim);
    let mut order: Vec<String> = Vec::new();
    for _step_i in 0..16 {
        if !sim.has_pending_choice() {
            break;
        }
        let pending_rids: Vec<Option<i16>> = match sim.get_pending_choice() {
            Some(crate::ability::types::Choice::SelectAutoAbility { options, .. }) => {
                options.iter().map(|o| o.card_id).collect()
            }
            _ => Vec::new(),
        };
        let acts = generate_possible_actions(&sim);
        if acts.is_empty() {
            break;
        }
        let chosen = bot_pick(&sim, &acts, me, kind, Route::Action);
        if !pending_rids.is_empty() {
            if let Some(idx) = chosen.parameters.as_ref().and_then(|p| p.card_id) {
                if let Some(Some(rid)) = pending_rids.get(idx.max(0) as usize) {
                    if let Some(inst) = tr.id_to_instance.get(rid) {
                        if cand_set.contains(inst.as_str()) && !order.contains(inst) {
                            order.push(inst.clone());
                        }
                    }
                }
            }
        }
        if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(&mut sim);
    }
    if order.is_empty() {
        return None;
    }
    for id in &cand_ids {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    log::debug!("[llcg-ordersim] bot order={order:?}");
    Some(order)
}

/// Tier-4 genuine simulation for Main-activated target prompts
/// (e.g. `hs_leave_play_wr_slot`): construct the source's UseAbility
/// action (prompt carries ability_index), execute it in the clone
/// via `simulate_activation`, and return the first bot-chosen
/// instance that is a prompt candidate. None → caller falls back.
fn simulate_activation_target(
    cache: &mut RoomCache,
    req: &BridgeRequest,
    prompt: &Value,
    candidates: &[Value],
) -> Option<String> {
    let tr = translate(cache, req).ok()?;
    let me = req.seat_idx();
    let kind = BotKind::parse(&req.bot);
    let rev: std::collections::HashMap<&str, i16> = tr
        .id_to_instance
        .iter()
        .map(|(k, v)| (v.as_str(), *k))
        .collect();
    let src_rid = *rev.get(s(prompt, "source_id")?)?;
    let ability_index = prompt
        .get("ability_index")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let cand_set: std::collections::HashSet<&str> = candidates
        .iter()
        .filter_map(|c| s(c, "instance_id"))
        .collect();
    let action = crate::game_setup::Action {
        description: "prompt sim (bridge)".to_string(),
        description_ja: None,
        action_type: ActionType::UseAbility,
        parameters: Some(crate::game_setup::ActionParameters {
            card_id: Some(src_rid),
            card_index: None,
            card_indices: None,
            stage_area_index: None,
            use_baton_touch: None,
            ability_index: Some(ability_index),
            base_cost: None,
            final_cost: None,
            available_areas: None,
            double_baton_pairs: None,
            disabled: None,
            display: None,
        }),
        selected: None,
    };
    // Execute in clone and drain pendings with the bot, resolving
    // chosen indices against the pending choice's zone list
    // (simulate_activation's capture assumes hand indices, which is
    // wrong for WR-zone picks).
    let mut sim = tr.gs.clone();
    if crate::game_setup::execute_action(&mut sim, &action).is_err() {
        return None;
    }
    crate::game_setup::settle_single_player_state(&mut sim);
    // Mirror PHP's candidate pool: the prompt opened BEFORE the
    // leave cost moved the source into the WR, so the source is not
    // a legal pick in the clone drain either.
    {
        let pl = sim.seat_player_mut(me);
        if let Some(pos) = pl.waitroom.cards.iter().position(|c| *c == src_rid) {
            pl.waitroom.remove_at(pos);
        }
    }
    for step_i in 0..8 {
        if !sim.has_pending_choice() {
            break;
        }
        let acts = generate_possible_actions(&sim);
        if acts.is_empty() {
            break;
        }
        let chosen = bot_pick(&sim, &acts, me, kind, Route::Action);
        log::debug!(
            "[llcg-actsim] step={step_i} pending={:?} chosen={:?} params={:?}",
            sim.get_pending_choice(),
            chosen.action_type,
            chosen.parameters
        );
        let p = chosen.parameters.as_ref();
        let zone_cards: Vec<i16> = match sim.get_pending_choice() {
            Some(crate::ability::types::Choice::SelectCard { zone, .. }) => {
                let pl = sim.seat_player(me);
                match zone.as_str() {
                    "hand" => pl.hand.cards.iter().copied().collect(),
                    "stage" => pl.stage.stage.iter().copied().filter(|c| *c >= 0).collect(),
                    _ => pl.waitroom.cards.iter().copied().collect(),
                }
            }
            _ => Vec::new(),
        };
        let mut resolved: Vec<String> = Vec::new();
        if let Some(cid) = p.and_then(|x| x.card_id) {
            if let Some(inst) = tr.id_to_instance.get(&cid) {
                resolved.push(inst.clone());
            }
        }
        if let Some(idxs) = p.and_then(|x| x.card_indices.as_ref()) {
            for &ix in idxs.iter() {
                if let Some(&rid) = zone_cards.get(ix) {
                    if let Some(inst) = tr.id_to_instance.get(&rid) {
                        resolved.push(inst.clone());
                    }
                }
            }
        }
        if let Some(t) = resolved.iter().find(|t| cand_set.contains(t.as_str())) {
            return Some(t.clone());
        }
        if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(&mut sim);
    }
    None
}

/// Tier-4: simulate an activation in a cloned Rust state and let the
/// bot policy answer any pending choices (discards, reveals, targets)
/// natively. Returns (discards, revealed, targets): PHP instance_ids
/// the simulation moved hand→waitroom, hand instances the policy
/// selected in choices (reveal picks stay in hand, so they are captured
/// from the chosen actions' indices, not from zone diffs), and stage
/// instances the policy targeted via chosen actions' card_id.
fn simulate_activation(
    tr: &Translated,
    action: &crate::game_setup::Action,
    kind: BotKind,
    me: u8,
    state: &Value,
    seat_pid: &str,
    php_ability_type: &str,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut sim = tr.gs.clone();
    let hand_before: Vec<i16> = sim.seat_player(me).hand.cards.iter().copied().collect();
    if let Err(e) = crate::game_setup::execute_action(&mut sim, action) {
        log::debug!("[llcg-sim] root execute failed: {e}");
        return (Vec::new(), Vec::new(), Vec::new());
    }
    crate::game_setup::settle_single_player_state(&mut sim);
    log::debug!(
        "[llcg-sim] pending_choice={} choice={:?} revealed_cards={:?}",
        sim.has_pending_choice(),
        sim.get_pending_choice(),
        sim.revealed_cards
    );
    // Reveal costs are auto-paid by the Rust engine (no pending choice):
    // the revealed ids land in `revealed_cards`. Capture them first —
    // PHP requires exactly this pick as `reveal_card_id`.
    let mut revealed: Vec<String> = sim
        .revealed_cards
        .iter()
        .filter_map(|rid| tr.id_to_instance.get(rid).cloned())
        .collect();
    let mut targets: Vec<String> = Vec::new();
    for _ in 0..8 {
        if !sim.has_pending_choice() {
            break;
        }
        let acts = generate_possible_actions(&sim);
        if acts.is_empty() {
            break;
        }
        let mut chosen = bot_pick(&sim, &acts, me, kind, Route::Action);
        // Reveal-cost activations have no skip path in PHP (the handler
        // throws without reveal_card_id), while the Rust model treats
        // the reveal as an optional cost the policy may decline. If the
        // policy skips, force the best legal reveal pick (a Live from
        // hand) so model and referee agree on what activation means.
        if chosen.action_type == ActionType::ChoiceSkip
            && php_ability_type.contains("reveal")
        {
            let hand_now: Vec<i16> = sim.seat_player(me).hand.cards.iter().copied().collect();
            let forced = acts.iter().find(|a| {
                let p = a.parameters.as_ref();
                let id_opt = p.and_then(|x| x.card_id);
                let idxs = p.and_then(|x| x.card_indices.as_ref());
                let cand_ids: Vec<i16> = match (id_opt, idxs) {
                    (Some(cid), _) => vec![cid],
                    (None, Some(idxs)) => idxs
                        .iter()
                        .filter_map(|&ix| hand_now.get(ix).copied())
                        .collect(),
                    _ => Vec::new(),
                };
                cand_ids.iter().any(|cid| {
                    tr.id_to_instance
                        .get(cid)
                        .and_then(|inst| find_php_member(state, seat_pid, inst))
                        .map_or(false, |m| {
                            s(m, "card_type_en") == Some("Live")
                                || s(m, "card_type") == Some("ライブ")
                        })
                })
            });
            if let Some(f) = forced {
                log::debug!("[llcg-sim] forcing reveal pick over policy skip");
                chosen = f.clone();
            }
        }
        log::debug!(
            "[llcg-sim] choice step: acts={} chosen={:?} params={:?}",
            acts.len(),
            chosen.action_type,
            chosen.parameters
        );
        if let Some(p) = chosen.parameters.as_ref() {
            let hand_now: Vec<i16> = sim.seat_player(me).hand.cards.iter().copied().collect();
            if let Some(idxs) = p.card_indices.as_ref() {
                for &ix in idxs.iter() {
                    if let Some(&rid) = hand_now.get(ix) {
                        if let Some(inst) = tr.id_to_instance.get(&rid) {
                            if !revealed.contains(inst) {
                                revealed.push(inst.clone());
                            }
                        }
                    }
                }
            }
            if let Some(cid) = p.card_id {
                if let Some(inst) = tr.id_to_instance.get(&cid) {
                    if !revealed.contains(inst) {
                        revealed.push(inst.clone());
                    }
                    // Stage-target picks arrive as card_id on a stage
                    // member (either seat's stage in the clone).
                    let on_stage = sim
                        .seat_player(0)
                        .stage
                        .stage
                        .contains(&cid)
                        || sim.seat_player(1).stage.stage.contains(&cid);
                    if on_stage && !targets.contains(inst) {
                        targets.push(inst.clone());
                    }
                }
            }
        }
        if crate::game_setup::execute_action(&mut sim, &chosen).is_err() {
            break;
        }
        crate::game_setup::settle_single_player_state(&mut sim);
    }
    let waitroom: std::collections::HashSet<i16> =
        sim.seat_player(me).waitroom.cards.iter().copied().collect();
    let discards = hand_before
        .iter()
        .filter(|id| waitroom.contains(id))
        .filter_map(|id| tr.id_to_instance.get(id).cloned())
        .collect();
    (discards, revealed, targets)
}

fn map_main_action(
    action: &crate::game_setup::Action,
    tr: &Translated,
    state: &Value,
    seat_pid: &str,
    kind: BotKind,
    me: u8,
) -> Result<(String, Value), String> {
    let p = action.parameters.as_ref();
    let inst_of = |id: Option<i16>| -> Option<String> {
        id.and_then(|x| tr.id_to_instance.get(&x).cloned())
    };
    match action.action_type {
        ActionType::PlayMemberToStage => {
            let card_id = inst_of(p.and_then(|x| x.card_id))
                .ok_or_else(|| "play_member without card".to_string())?;
            let slot = p
                .and_then(|x| x.stage_area.clone())
                .unwrap_or_else(|| "center".into());
            let mut data = json!({ "card_id": card_id, "slot": slot });
            if p.and_then(|x| x.use_baton_touch).unwrap_or(false) {
                // Baton target = current occupant instance in that slot.
                if let Some(occ) = state
                    .get("players")
                    .and_then(|ps| ps.get(seat_pid))
                    .and_then(|pl| pl.get("stage"))
                    .and_then(|st| st.get(slot.as_str()))
                {
                    if let Some(occ_inst) = s(occ, "instance_id") {
                        data["baton_id"] = json!(occ_inst);
                    }
                }
            }
            Ok(("play_member".into(), data))
        }
        ActionType::UseAbility => {
            let card_id = inst_of(p.and_then(|x| x.card_id))
                .ok_or_else(|| "use_ability without card".to_string())?;
            let ability_index = p.and_then(|x| x.ability_index).unwrap_or(0);
            let php_idx = php_mapped_index(
                state,
                seat_pid,
                &card_id,
                ability_index,
                &tr.gs.card_database,
                p.and_then(|x| x.card_id).unwrap_or(-1),
            );
            let mut data = json!({ "card_id": card_id.clone(), "ability_index": php_idx });
            // Many PHP activated abilities charge the discard in the
            // activation payload itself (`Must discard exactly N card(s)`
            // otherwise). Rust models that as an internal pending choice
            // the bridge never sees, so inject the cheapest-N hand picks.
            let ability = find_php_ability(state, seat_pid, &card_id, php_idx);
            let need = ability
                .as_ref()
                .and_then(|ab| {
                    ab.get("discard")
                        .and_then(Value::as_u64)
                        .or_else(|| ab.get("exact_total").and_then(Value::as_u64))
                })
                .unwrap_or(0) as usize;
            // Tier 4: simulate once  Ethe bot policy answers pending
            // choices (discards, reveals) in the Rust model; harvest
            // both hand→waitroom discards and policy reveal picks.
            let ab_type = ability
                .as_ref()
                .and_then(|ab| s(ab, "type"))
                .unwrap_or("")
                .to_string();
            let (simulated, revealed, targets) =
                simulate_activation(tr, action, kind, me, state, seat_pid, &ab_type);
            // Policy stage-target picks (handlers read target_id /
            // member_id depending on type; extra keys are ignored).
            if let Some(t0) = targets.first() {
                data["target_id"] = json!(t0);
                data["member_id"] = json!(t0);
            }
            if ab_type.contains("reveal") && !revealed.is_empty() {
                // PHP validates a Live card for reveal_live_* types.
                let hand = state
                    .get("players")
                    .and_then(|ps| ps.get(seat_pid))
                    .and_then(|pl| pl.get("hand"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let is_live = |inst: &str| {
                    hand.iter()
                        .find(|c| s(c, "instance_id") == Some(inst))
                        .map_or(false, |c| {
                            s(c, "card_type_en") == Some("Live")
                                || s(c, "card_type") == Some("ライブ")
                        })
                };
                let pick = revealed
                    .iter()
                    .find(|inst| is_live(inst))
                    .or_else(|| revealed.first())
                    .cloned();
                if let Some(pick) = pick {
                    data["reveal_card_id"] = json!(pick);
                }
            }
            if need > 0 {
                if simulated.len() >= need {
                    data["discard_ids"] = json!(simulated[..need].to_vec());
                } else if let Some(hand) = state
                    .get("players")
                    .and_then(|ps| ps.get(seat_pid))
                    .and_then(|pl| pl.get("hand"))
                    .and_then(Value::as_array)
                {
                    // Fallback injection: cheapest hand cards.
                    let mut ranked: Vec<&Value> = hand
                        .iter()
                        .filter(|c| s(c, "instance_id") != Some(card_id.as_str()))
                        .collect();
                    ranked.sort_by_key(|c| card_score(c));
                    let ids: Vec<String> = ranked
                        .iter()
                        .take(need)
                        .filter_map(|c| s(c, "instance_id").map(str::to_string))
                        .collect();
                    if !ids.is_empty() {
                        data["discard_ids"] = json!(ids);
                    }
                }
            }
            Ok(("activate_ability".into(), data))
        }
        ActionType::Pass | ActionType::PassRemaining | ActionType::DrawCard => {
            Ok(("end_main".into(), json!({})))
        }
        ActionType::Concede => Ok(("resign".into(), json!({}))),
        other => Err(format!("unmapped_rust_action:{other:?}")),
    }
}
