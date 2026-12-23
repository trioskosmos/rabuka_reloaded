//! Behavioural tests for the lltcgweb bridge (`game::llcg`): synthetic PHP
//! filtered states in, PHP action payloads out. No pipeline artifacts are
//! read; every assertion is on the observable bridge decision.

use rabuka_engine::game::llcg::{pick_action, BridgeRequest, RoomCache};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// cards.json is parsed ONCE for the whole file (it was re-parsed per
/// test: ~2.4s × ~300 tests). Each test still gets its own RoomCache
/// (empty room map); only the immutable templates are shared.
fn cache() -> RoomCache {
    static TEMPLATES: OnceLock<Arc<Vec<rabuka_engine::card::Card>>> = OnceLock::new();
    let templates = TEMPLATES
        .get_or_init(|| {
            Arc::new(
                rabuka_engine::card_loader::CardLoader::load_cards_from_file(Path::new(
                    "../cards/cards.json",
                ))
                .expect("card db"),
            )
        })
        .clone();
    RoomCache::with_templates(templates)
}

fn card(inst: &str, no: &str, extra: Value) -> Value {
    let mut c = json!({
        "instance_id": inst,
        "card_no": no,
        "card_type_en": "Member",
        "cost": 4,
        "blade": 1,
        "hearts": [{"color": "pink", "count": 1}],
        "blade_hearts": [],
    });
    if let Some(m) = extra.as_object() {
        for (k, v) in m {
            c[k] = v.clone();
        }
    }
    c
}

fn energy(inst: &str, active: bool) -> Value {
    json!({
        "instance_id": inst,
        "card_no": "LL-E-001-SD",
        "card_type_en": "Energy",
        "active": active,
    })
}

fn player(pid: &str, hand: Vec<Value>) -> Value {
    json!({
        "id": pid,
        "name": pid,
        "hand": hand,
        "hand_count": hand.len(),
        "energy_zone": [energy("e1", true), energy("e2", true), energy("e3", true)],
        "main_deck": [],
        "main_deck_count": 54,
        "energy_deck": [],
        "energy_deck_count": 9,
        "stage": {"left": Value::Null, "center": Value::Null, "right": Value::Null},
        "waiting_room": [],
        "live_zone": [],
        "success_lives": [],
        "ready_mulligan": false,
        "score": 0,
        // The leak: bridge must ignore this entirely.
        "deck_snapshot": {"main_nos": ["PL!N-sd1-001-SD"], "energy_nos": ["LL-E-001-SD"]},
    })
}

fn base_state(phase: &str) -> Value {
    json!({
        "status": "playing",
        "phase": phase,
        "turn": 1,
        "seq": 7,
        "first_player": "p1",
        "active_player": "p1",
        "players": {
            "p1": player("p1", vec![
                card("h1", "PL!N-sd1-001-SD", json!({})),
                card("h2", "PL!N-sd1-002-SD", json!({})),
            ]),
            "p2": player("p2", vec![]),
        },
    })
}

fn req(cache_room: &str, seat: &str, state: Value) -> BridgeRequest {
    BridgeRequest {
        room_id: cache_room.to_string(),
        seat: seat.to_string(),
        bot: "v8".to_string(),
        seed: 42,
        state,
        our_main: vec!["PL!N-sd1-001-SD".into(); 60],
        our_energy: vec!["LL-E-001-SD".into(); 12],
        opp_main: Some(vec!["PL!N-sd1-001-SD".into(); 60]),
        opp_energy: Some(vec!["LL-E-001-SD".into(); 12]),
        open_deck_order: false,
        feedback: None,
    }
}

#[test]
fn coin_flip_acknowledges_when_not_ready() {
    let mut cache = cache();
    let mut state = base_state("coin_flip");
    state["coin_flip"] = json!({"winner": "p1", "ready": {"p1": false, "p2": false}});
    let out = pick_action(&mut cache, &req("T1", "p2", state));
    assert_eq!(out["type"], "ack_coin_flip", "out: {out}");
}

#[test]
fn main_phase_returns_php_action_for_active_seat() {
    let mut cache = cache();
    let state = base_state("main_first");
    let out = pick_action(&mut cache, &req("T2", "p1", state));
    let typ = out["type"].as_str().unwrap_or("");
    assert!(
        ["play_member", "activate_ability", "end_main"].contains(&typ),
        "expected a main-phase PHP action, got {out}"
    );
    if typ == "play_member" {
        // Instance mapping round-trips: card_id must be a PHP instance_id.
        let cid = out["data"]["card_id"].as_str().unwrap_or("");
        assert!(["h1", "h2"].contains(&cid), "bad instance mapping: {out}");
        let slot = out["data"]["slot"].as_str().unwrap_or("");
        assert!(["left", "center", "right"].contains(&slot), "bad slot: {out}");
    }
}

#[test]
fn main_phase_waits_when_not_active() {
    let mut cache = cache();
    let state = base_state("main_first");
    let out = pick_action(&mut cache, &req("T3", "p2", state));
    assert_eq!(out["type"], Value::Null, "p2 must not act in main_first: {out}");
    let err = out["error"].as_str().unwrap_or("");
    assert!(err.contains("not_our_turn"), "err: {out}");
}

#[test]
fn prompt_pick_returns_candidate_instance() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_wr_to_hand",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("c1", "PL!N-sd1-003-SD", json!({"cost": 9})),
            card("c2", "PL!N-sd1-004-SD", json!({"cost": 1, "blade": 3})),
        ],
    });
    let out = pick_action(&mut cache, &req("T4", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    let cid = out["data"]["card_id"].as_str().unwrap_or("");
    assert_eq!(cid, "c2", "best candidate expected: {out}");
}

/// Discard ranking is lowest net play-value (`card_score` ascending):
/// the 9-cost vanilla (score 2+2-9 < 0) is discarded over the playable
/// 1-cost card (2+2-1 > 0) — dead expensive cards leave first.
#[test]
fn prompt_discard_pays_lowest_value_from_hand() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!N-sd1-001-SD", json!({"cost": 9})),
        card("h2", "PL!N-sd1-002-SD", json!({"cost": 1})),
    ]);
    state["pending_prompt"] = json!({
        "type": "mandatory_discard_after_draw",
        "responder": "p1",
        "owner": "p1",
        "need": 1,
    });
    let out = pick_action(&mut cache, &req("T5", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    assert_eq!(out["data"]["discard_ids"][0], "h1", "lowest play-value expected: {out}");
}

#[test]
fn prompt_yes_no_optional() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T6", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    assert_eq!(out["data"]["choice"], "yes", "out: {out}");
}

#[test]
fn unmapped_prompt_is_reported_not_guessed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "some_brand_new_prompt_xyz",
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T7", "p1", state));
    assert_eq!(out["meta"]["unmapped"], true, "out: {out}");
    let err = out["error"].as_str().unwrap_or("");
    assert!(err.contains("some_brand_new_prompt_xyz"), "out: {out}");
}

#[test]
fn live_set_for_current_player_returns_setup_or_end() {
    let mut cache = cache();
    let mut state = base_state("live_set");
    state["live_ready"] = json!({"p1": false, "p2": false});
    let out = pick_action(&mut cache, &req("T8", "p1", state));
    let typ = out["type"].as_str().unwrap_or("");
    assert!(
        ["set_live_cards", "end_live_set"].contains(&typ),
        "expected live-set action, got {out}"
    );
    if typ == "set_live_cards" {
        let ids = out["data"]["card_ids"].as_array().expect("card_ids");
        assert!(!ids.is_empty() && ids.len() <= 3, "out: {out}");
        for id in ids {
            let v = id.as_str().unwrap_or("");
            assert!(["h1", "h2"].contains(&v), "bad instance: {out}");
        }
    }
}

/// Regression for the ssd1_reveal_group_deck freeze: a `pick_hand` step
/// must be answered with a card pick even though the prompt still carries
/// yes/no choices from its confirm step.
#[test]
fn step_pick_hand_answers_card_not_yes() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "ssd1_reveal_group_deck",
        "step": "pick_hand",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
        "candidates": [
            card("c1", "PL!N-sd1-003-SD", json!({"cost": 9})),
            card("c2", "PL!N-sd1-004-SD", json!({"cost": 1, "blade": 3})),
        ],
    });
    let out = pick_action(&mut cache, &req("T10", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    // Reveal policy: weakest candidate (c1 card_score -5 < c2's 7) goes
    // to deck bottom; the strong card stays in hand. (Was c2 under the
    // generic strongest-pick, which then buried it via generic bottom.)
    assert_eq!(out["data"]["card_id"], "c1", "pick step must pick a card: {out}");
}

#[test]
fn order_sources_returns_every_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "live_start_order_sources",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("c1", "PL!N-sd1-001-SD", json!({})),
            card("c2", "PL!N-sd1-002-SD", json!({})),
            card("c3", "PL!N-sd1-003-SD", json!({})),
        ],
    });
    let out = pick_action(&mut cache, &req("T11", "p1", state));
    let ids = out["data"]["card_ids"].as_array().expect("card_ids");
    assert_eq!(ids.len(), 3, "every candidate exactly once: {out}");
}

#[test]
fn surveil_arrange_partitions_all_looked_cards() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "surveil_arrange",
        "responder": "p1",
        "owner": "p1",
        "looked_cards": [
            card("c1", "PL!N-sd1-001-SD", json!({"cost": 9})),
            card("c2", "PL!N-sd1-002-SD", json!({"cost": 1, "blade": 3})),
            card("c3", "PL!N-sd1-003-SD", json!({"cost": 2})),
            card("c4", "PL!N-sd1-004-SD", json!({"cost": 3})),
        ],
    });
    let out = pick_action(&mut cache, &req("T12", "p1", state));
    let top = out["data"]["top_ids"].as_array().expect("top_ids");
    let wr = out["data"]["wr_ids"].as_array().expect("wr_ids");
    assert_eq!(top.len() + wr.len(), 4, "partition covers all: {out}");
    assert!(top.iter().any(|v| v == "c2"), "best card stays on top: {out}");
}

#[test]
fn pick_member_return_energy_payload() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_member_return_energy",
        "responder": "p1",
        "owner": "p1",
        "members": [{"instance_id": "m1", "slot": "center", "stacked_count": 3}],
    });
    let out = pick_action(&mut cache, &req("T13", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    assert_eq!(out["data"]["member_id"], "m1", "out: {out}");
    assert_eq!(out["data"]["count"], 3, "out: {out}");
}

#[test]
fn deck_bottom_prompt_discards_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!N-sd1-001-SD", json!({"cost": 9})),
        card("h2", "PL!N-sd1-002-SD", json!({"cost": 1, "blade": 3})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp5_draw_deck_bottom",
        "responder": "p1",
        "owner": "p1",
        "bottom_count": 1,
    });
    let out = pick_action(&mut cache, &req("T14", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    assert_eq!(out["data"]["discard_ids"][0], "h1", "cheapest-by-value: {out}");
}

#[test]
fn wait_pick_members_returns_member_ids() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "optional_wait_up_to_group_live_score",
        "step": "pick_members",
        "responder": "p1",
        "owner": "p1",
        "max_wait": 2,
        "stage_members": [
            card("m1", "PL!N-sd1-001-SD", json!({})),
            card("m2", "PL!N-sd1-002-SD", json!({})),
            card("m3", "PL!N-sd1-003-SD", json!({})),
        ],
    });
    let out = pick_action(&mut cache, &req("T15", "p1", state));
    let ids = out["data"]["member_ids"].as_array().expect("member_ids");
    assert_eq!(ids.len(), 2, "up to max_wait: {out}");
}

#[test]
fn eligible_ids_restrict_candidate_pool() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_looked_deck_hand",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("c1", "PL!N-sd1-001-SD", json!({"cost": 1, "blade": 9})),
            card("c2", "PL!N-sd1-002-SD", json!({"cost": 9})),
        ],
        "eligible_ids": ["c2"],
    });
    let out = pick_action(&mut cache, &req("T16", "p1", state));
    assert_eq!(out["data"]["card_id"], "c2", "eligibility wins over score: {out}");
}

/// Tier 2+3: a member whose PHP dict shows the ability already used
/// (`_auto_uses_0` exhausted / `abilities_used` key) must not be
/// proposed for activation — the filter drops it before the bot picks.
#[test]
fn spent_ability_is_not_proposed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    let mut member = card("s1", "PL!N-sd1-001-SD", json!({}));
    member["abilities"] = json!([{
        "trigger": "activated",
        "type": "test_activated",
        "once_per_turn": true,
        "max_uses_per_turn": 1,
    }]);
    member["_auto_uses_0"] = json!(1);
    state["players"]["p1"]["stage"]["center"] = member;
    let out = pick_action(&mut cache, &req("T17", "p1", state));
    let typ = out["type"].as_str().unwrap_or("");
    let cid = out["data"]["card_id"].as_str().unwrap_or("");
    assert!(
        !(typ == "activate_ability" && cid == "s1"),
        "spent ability must befiltered: {out}"
    );
}

/// Tier 3 energy gate: activated ability whose PHP energy_cost
/// exceeds active Energy must not be proposed (filter drops it
/// before the bot picks; clone generation alone would offer it).
#[test]
fn unaffordable_ability_is_not_proposed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    let mut member = card("s1", "PL!N-sd1-001-SD", json!({}));
    member["abilities"] = json!([{
        "trigger": "activated",
        "type": "test_activated",
        "energy_cost": 3,
    }]);
    state["players"]["p1"]["stage"]["center"] = member;
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    let out = pick_action(&mut cache, &req("T131", "p1", state));
    let typ = out["type"].as_str().unwrap_or("");
    let cid = out["data"]["card_id"].as_str().unwrap_or("");
    assert!(
        !(typ == "activate_ability" && cid == "s1"),
        "unaffordable ability must be filtered: {out}"
    );
}

/// Harvested stuck-room regression (ssd1_play_wr_empty pick_slot):
/// must answer {slot} from prompt.slots, not a card pick.
#[test]
fn pick_slot_step_answers_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("s1", "PL!S-sd1-018-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "ssd1_play_wr_empty",
        "step": "pick_slot",
        "responder": "p1",
        "owner": "p1",
        "card_id": "w1",
        "slots": ["left", "center", "right"],
        "candidates": [card("w1", "PL!S-sd1-014-SD", json!({}))],
    });
    let out = pick_action(&mut cache, &req("T18", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    let slot = out["data"]["slot"].as_str().unwrap_or("");
    assert!(["left", "right"].contains(&slot), "empty slot expected: {out}");
}

/// wait_opponent_stage_pick: slots payload, caps respected, strongest
/// legal opponent member chosen.
#[test]
fn wait_opponent_pick_returns_slots_within_caps() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "wait_opponent_stage_pick",
        "step": "pick_opp_wait",
        "responder": "p1",
        "owner": "p1",
        "opp": "p2",
        "max_cost": 4,
        "candidates": [
            card("o1", "PL!N-sd1-001-SD", json!({"cost": 9, "blade": 9, "slot": "left"})),
            card("o2", "PL!N-sd1-002-SD", json!({"cost": 2, "blade": 5, "slot": "center"})),
            card("o3", "PL!N-sd1-003-SD", json!({"cost": 1, "blade": 1, "slot": "right"})),
        ],
    });
    let out = pick_action(&mut cache, &req("T19", "p1", state));
    assert_eq!(out["type"], "resolve_prompt", "out: {out}");
    assert_eq!(out["data"]["slots"][0], "center", "strongest legal: {out}");
}

#[test]
fn formation_assign_answers_slot() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "optional_formation_change_group",
        "step": "assign",
        "responder": "p1",
        "owner": "p1",
        "assign_index": 0,
        "target_slots": ["left", "center", "right"],
        "assign_queue": [
            {"instance_id": "m1", "slot": "left", "from_slot": "left"},
            {"instance_id": "m2", "slot": "center", "from_slot": "center"},
        ],
        "choices": [],
    });
    let out = pick_action(&mut cache, &req("T20", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "keep-in-place is legal: {out}");
}

#[test]
fn swap_area_prefers_empty_center() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("s1", "PL!N-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "optional_swap_area_on_enter",
        "responder": "p1",
        "owner": "p1",
        "source_id": "s1",
        "source_slot": "left",
        "choices": ["skip", "left", "center", "right"],
    });
    let out = pick_action(&mut cache, &req("T21", "p1", state));
    assert_eq!(out["data"]["choice"], "center", "empty center preferred: {out}");
}

/// Tier-5 regression fixtures: minimized states harvested from real
/// abandoned rooms (docker games volume) whose prompts froze the
/// pre-fix bridge. Named cases pin each stuck shape's exact payload
/// key; the dynamic scan then asserts every remaining harvested room
/// (44 total in `harvest_all/`) answers without an adapter failure:
/// prompt rooms must resolve with a mapped (non-unmapped) payload,
/// main-phase rooms must yield a legal main action.
#[test]
fn harvested_room_fixtures_answer_correctly() {
    let named: [(&str, &str); 7] = [
        ("559C85E0", "slot"),
        ("270CCB4C", "slots"),
        ("9F9195FB", "card_id"),
        ("19C4D21B", "choice"), // eligible_ids=[] + optional: handler-correct answer is skip/confirm
        ("5CA9F7A5", "slot"),
        ("ACAA6C23", "slots"),
        ("022D46C6", ""),
    ];
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/llcg_fixtures");
    let mut cache = cache();
    let mut failures: Vec<String> = Vec::new();
    let mut scanned = 0usize;
    let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(base.join("harvest_all"))
        .expect("harvest_all fixtures dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    entries.sort();
    for path in &entries {
        let room = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        let expect_key = named
            .iter()
            .find(|(r, _)| *r == room.as_str())
            .map(|(_, k)| *k);
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                failures.push(format!("{room}: unreadable fixture: {e}"));
                continue;
            }
        };
        let state: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                failures.push(format!("{room}: bad fixture json: {e}"));
                continue;
            }
        };
        let prompt = &state["pending_prompt"];
        let prompt_is_null = prompt.is_null();
        let prompt_type = prompt["type"].as_str().unwrap_or("").to_string();
        let seat_owned: String = if prompt.is_null() {
            state["active_player"].as_str().unwrap_or("p1").to_string()
        } else {
            prompt["responder"]
                .as_str()
                .or_else(|| prompt["owner"].as_str())
                .unwrap_or("p1")
                .to_string()
        };
        let snap = state["players"][seat_owned.as_str()]["deck_snapshot"].clone();
        let list = |k: &str| -> Vec<String> {
            snap[k].as_array().map_or_else(Vec::new, |a| {
                a.iter().filter_map(Value::as_str).map(str::to_string).collect()
            })
        };
        let our_main = list("main_nos");
        let our_energy = list("energy_nos");
        let r = BridgeRequest {
            room_id: room.clone(),
            seat: seat_owned.clone(),
            bot: "v8".to_string(),
            seed: 7,
            state,
            our_main,
            our_energy,
            opp_main: None,
            opp_energy: None,
            open_deck_order: false,
            feedback: None,
        };
        let out = pick_action(&mut cache, &r);
        scanned += 1;
        if let Some(key) = expect_key {
            if key.is_empty() {
                let typ = out["type"].as_str().unwrap_or("");
                if !["play_member", "activate_ability", "end_main", "resolve_prompt"]
                    .contains(&typ)
                {
                    failures.push(format!("{room}: main freeze, no legal action: {out}"));
                }
            } else if out["type"] != "resolve_prompt"
                || out["data"].get(key).is_none()
            {
                failures.push(format!("{room}: expected {key} payload: {out}"));
            }
        } else if !prompt_is_null {
            // Unnamed prompt room (same stuck shapes as named ones):
            // must resolve with a mapped, non-empty payload.
            let mapped = out["meta"]["unmapped"] != true;
            let payload_ok = out["data"].as_object().is_some_and(|o| !o.is_empty());
            if out["type"] != "resolve_prompt" || !mapped || !payload_ok {
                failures.push(format!(
                    "{room} prompt {prompt_type}: unmapped/failed: {out}"
                ));
            }
        } else {
            // Unnamed main-phase room: legal main action or a clean
            // waiting error — never a translate/bridge failure.
            let typ = out["type"].as_str().unwrap_or("");
            let err = out["error"].as_str().unwrap_or("");
            let clean_wait = err.contains("waiting_") || err.contains("not_our_turn");
            if ![
                "play_member", "activate_ability", "end_main", "resolve_prompt",
                "live_show_ack", "set_live_cards", "end_live_set", "mulligan",
                "ack_coin_flip", "choose_first_player",
            ]
                .contains(&typ)
                && !clean_wait
            {
                failures.push(format!("{room}: main room failed: {out}"));
            }
        }
    }
    assert!(scanned >= 44, "expected >=44 harvested fixtures, scanned {scanned}");
    assert!(
        failures.is_empty(),
        "{} harvested-room failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Tier-4 reveal extraction: Yoshiko (PL!S-pb1-006-R) has a Rust-parsed
/// reveal-a-Live cost. When the bot activates her, the bridge payload
/// must carry `reveal_card_id` naming a Live instance from hand (the
/// simulation's policy pick), never a Member.
#[test]
fn reveal_activation_carries_reveal_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    let mut yoshiko = card("y1", "PL!S-pb1-006-R", json!({}));
    yoshiko["abilities"] = json!([{
        "trigger": "activated",
        "type": "reveal_live_opp_discard_or_blade",
        "once_per_turn": true,
        "blade_amount": 4,
    }]);
    state["players"]["p1"]["stage"]["center"] = yoshiko;
    state["players"]["p1"]["hand"] = json!([
        card("L1", "PL!S-sd1-021-SD", json!({"card_type_en": "Live", "cost": 0})),
        card("M1", "PL!N-sd1-001-SD", json!({"cost": 15})),
    ]);
    // v15 activates here (probe-verified); the Rust policy tries to
    // SKIP the optional reveal cost, but PHP has no skip path — the
    // bridge must force a reveal pick via simulation. Unconditional:
    // activation + reveal_card_id == the only Live in hand.
    let mut r = req("T22", "p1", state);
    r.bot = "v15".to_string();
    let out = pick_action(&mut cache, &r);
    assert_eq!(out["type"], "activate_ability", "expected activation: {out}");
    assert_eq!(
        out["data"]["reveal_card_id"], "L1",
        "reveal pick must be the Live in hand: {out}"
    );
}

/// Tier-2 bonus hearts: Umi prints pink+purple; Live sd1-019 needs
/// pink+yellow+purple. Only the granted yellow bonus heart (PHP
/// `bonus_hearts:["yellow"]`) lets the Live pass — the bot must set it.
#[test]
fn bonus_hearts_complete_live_requirement() {
    let mut cache = cache();
    let mut state = base_state("live_set");
    state["live_ready"] = json!({"p1": false, "p2": false});
    let mut umi = card("u1", "PL!-sd1-013-SD", json!({}));
    umi["bonus_hearts"] = json!(["yellow"]);
    state["players"]["p1"]["stage"]["center"] = umi;
    state["players"]["p1"]["hand"] = json!([
        card("L1", "PL!-sd1-019-SD", json!({"card_type_en": "Live"})),
        card("M1", "PL!N-sd1-001-SD", json!({})),
    ]);
    let out = pick_action(&mut cache, &req("T23", "p1", state));
    assert_eq!(out["type"], "set_live_cards", "passing live must be set: {out}");
    let ids: Vec<&str> = out["data"]["card_ids"]
        .as_array()
        .expect("card_ids")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(ids.contains(&"L1"), "the passing Live must be set: {out}");
}

/// Tier-3 energy gate: an activated ability costing more active
/// energy than available (per the PHP dict) must never be proposed.
#[test]
fn energy_gate_blocks_unpayable_activation() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    let mut yoshiko = card("y1", "PL!S-pb1-006-R", json!({}));
    yoshiko["abilities"] = json!([{
        "trigger": "activated",
        "type": "reveal_live_opp_discard_or_blade",
        "energy_cost": 99,
        "once_per_turn": true,
    }]);
    state["players"]["p1"]["stage"]["center"] = yoshiko;
    state["players"]["p1"]["hand"] = json!([
        card("L1", "PL!S-sd1-021-SD", json!({"card_type_en": "Live", "cost": 0})),
    ]);
    let mut r = req("T24", "p1", state);
    r.bot = "v15".to_string();
    let out = pick_action(&mut cache, &r);
    let typ = out["type"].as_str().unwrap_or("");
    let cid = out["data"]["card_id"].as_str().unwrap_or("");
    assert!(
        !(typ == "activate_ability" && cid == "y1"),
        "unpayable activation must be gated: {out}"
    );
}

/// Ability-index remapping: PL!SP-sd2-002-SD2 lists [activated, auto]
/// in PHP but [auto, activated] in Rust. Harvested room 08EF0EB5's
/// activation must carry the PHP index (0), not the Rust index (1).
#[test]
fn ability_index_remapped_to_php_order() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/llcg_fixtures/harvest_all/08EF0EB5.json");
    let text = std::fs::read_to_string(&path).expect("fixture 08EF0EB5");
    let state: Value = serde_json::from_str(&text).expect("fixture json");
    let seat = state["active_player"].as_str().unwrap_or("p1").to_string();
    let snap = state["players"][seat.as_str()]["deck_snapshot"].clone();
    let list = |k: &str| -> Vec<String> {
        snap[k].as_array().map_or_else(Vec::new, |a| {
            a.iter().filter_map(Value::as_str).map(str::to_string).collect()
        })
    };
    let mut r = BridgeRequest {
        room_id: "08EF0EB5".to_string(),
        seat: seat.clone(),
        bot: "v15".to_string(),
        seed: 11,
        state,
        our_main: list("main_nos"),
        our_energy: list("energy_nos"),
        opp_main: None,
        opp_energy: None,
        open_deck_order: false,
        feedback: None,
    };
    let mut cache = cache();
    let out = pick_action(&mut cache, &r);
    assert_eq!(out["type"], "activate_ability", "expected activation: {out}");
    assert_eq!(
        out["data"]["ability_index"], 0,
        "PHP activated index for sd2-002 must be 0: {out}"
    );
    let _ = &mut r;
}

/// live_success_order_sources: handler requires EVERY candidate exactly
/// once in card_ids (permutation). Same shape branch as live_start.
#[test]
fn live_success_order_sources_returns_all_candidates() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "live_success_order_sources",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("L1", "PL!N-sd1-026-SD", json!({})),
            card("L2", "PL!N-sd1-025-SD", json!({})),
        ],
    });
    let out = pick_action(&mut cache, &req("T25", "p1", state));
    let ids: Vec<&str> = out["data"]["card_ids"]
        .as_array()
        .expect("card_ids")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(ids, vec!["L1", "L2"], "every candidate once: {out}");
}

/// choose_heart_modifier: pick the color with the largest deficit vs the
/// set lives' needs (yellow needed ×2, stage supplies pink only).
#[test]
fn choose_heart_modifier_picks_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["stage"]["center"] = card(
        "s1",
        "PL!-sd1-013-SD",
        json!({"hearts": [{"color": "pink", "count": 1}]}),
    );
    state["players"]["p1"]["live_zone"] = json!([
        card("L1", "PL!N-sd1-027-SD", json!({
            "required_hearts": [{"color": "yellow", "count": 2}, {"color": "pink", "count": 1}],
        })),
    ]);
    state["pending_prompt"] = json!({
        "type": "choose_heart_modifier",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yellow", "pink", "purple"],
        "ability": {"heart_choices": ["yellow", "pink", "purple"], "count": 1},
    });
    let out = pick_action(&mut cache, &req("T26", "p1", state));
    assert_eq!(out["data"]["choice"], "yellow", "max deficit color: {out}");
}

/// optional_wait_group_member_blade pick_member step: SINGULAR member_id,
/// weakest candidate sacrificed.
#[test]
fn wait_group_member_pick_returns_singular_member_id() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "optional_wait_group_member_blade",
        "step": "pick_member",
        "responder": "p1",
        "owner": "p1",
        "stage_members": [
            card("strong", "PL!N-sd1-012-SD", json!({"blade": 3, "hearts": [{"color": "pink", "count": 2}]})),
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 1, "hearts": [{"color": "purple", "count": 1}]})),
        ],
    });
    let out = pick_action(&mut cache, &req("T27", "p1", state));
    assert_eq!(out["data"]["member_id"], "weak", "weakest sacrificed: {out}");
    assert!(out["data"].get("member_ids").is_none(), "singular payload: {out}");
}

/// effect_discard_hand deck_top follow-up: handler reads card_ids (not
/// discard_ids) and reverses them onto the deck top — cheapest first.
#[test]
fn deck_top_discard_returns_card_ids_not_discard_ids() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!N-sd1-001-SD", json!({"cost": 0, "blade": 9})),
        card("h2", "PL!N-sd1-002-SD", json!({"cost": 9, "blade": 0})),
        card("h3", "PL!N-sd1-003-SD", json!({"cost": 0, "blade": 4})),
    ]);
    state["pending_prompt"] = json!({
        "type": "effect_discard_hand",
        "pick_mode": "deck_top",
        "count": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T28", "p1", state));
    let ids: Vec<&str> = out["data"]["card_ids"]
        .as_array()
        .expect("card_ids")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(ids, vec!["h2", "h3"], "cheapest first (ends on top): {out}");
    assert!(out["data"].get("discard_ids").is_none(), "deck_top key: {out}");
}

/// on_enter_blade_self_and_pick_group: handler reads data.slot; grant to
/// the strongest ACTIVE candidate (waited members wasted).
#[test]
fn on_enter_blade_pick_returns_slot_of_strongest_active() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "on_enter_blade_self_and_pick_group",
        "amount": 2,
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("w1", "PL!SP-sd2-012-SD2", json!({"blade": 1, "slot": "left"})),
            card("w2", "PL!SP-sd2-007-SD2", json!({"blade": 5, "slot": "right", "in_wait": true})),
        ],
    });
    let out = pick_action(&mut cache, &req("T29", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "active beats waited: {out}");
}

/// auto_on_ally_wait_activate_blade pick_waited step: {member_id} of the
/// strongest waited candidate (their CPU: highest blade).
#[test]
fn ally_wait_pick_waited_returns_strongest_member_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "auto_on_ally_wait_activate_blade",
        "step": "pick_waited",
        "responder": "p1",
        "owner": "p1",
        "waited_candidates": [
            card("a1", "PL!N-sd1-001-SD", json!({"blade": 1, "slot": "left"})),
            card("a2", "PL!N-sd1-002-SD", json!({"blade": 4, "slot": "right"})),
        ],
    });
    let out = pick_action(&mut cache, &req("T30", "p1", state));
    assert_eq!(out["data"]["member_id"], "a2", "strongest waited: {out}");
    assert_eq!(out["data"]["slot"], "right", "slot echoed: {out}");
}

/// optional_discard_prompt: filter live — must discard the Live even
/// though a Member is cheaper; pay flag set for the energy cost.
#[test]
fn optional_discard_prompt_respects_live_filter() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("m1", "PL!N-sd1-001-SD", json!({"cost": 1})),
        card("L1", "PL!N-sd1-026-SD", json!({"cost": 9, "card_type_en": "Live"})),
    ]);
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "card_no": "LL-E-001-SD", "active": true},
        {"instance_id": "e2", "card_no": "LL-E-001-SD", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_prompt",
        "responder": "p1",
        "owner": "p1",
        "ability": {"type": "optional_discard_prompt", "discard": 1, "filter": "live", "energy_cost": 2},
    });
    let out = pick_action(&mut cache, &req("T31", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "payable+filter satisfied: {out}");
    assert_eq!(out["data"]["discard_ids"][0], "L1", "must discard the Live: {out}");
    assert_eq!(out["data"]["pay"], true, "energy cost flagged: {out}");
}

/// ssd1_live_start_draw confirm: yes while deck can be drawn from.
#[test]
fn ssd1_live_start_draw_confirms_yes_with_deck() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "ssd1_live_start_draw",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T32", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "draw when deck non-empty: {out}");
}

/// Replay drain alignment: the clone re-prompts SelectAutoAbility for
/// the REMAINING live-start entries after Ayumu resolves (PHP orders
/// once). The recorded Karin discard answer queued behind that
/// re-prompt must not be consumed by it — otherwise the bot fallback
/// answers Karin's discard (skips) and her +2 self-grant is lost
/// (blade_mods 1 instead of Ayumu+1 + self+2 = 3). Isolated from the
/// recorded-game replay diff (turn-6 Karin grant).
#[test]
fn replay_order_reprompt_does_not_burn_discard_answer() {
    let mut cache = cache();
    let mut state = base_state("live_set");
    state["players"]["p1"]["stage"]["center"] =
        card("a1", "PL!N-sd1-001-SD", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("k1", "PL!N-sd1-004-SD", json!({}));
    state["players"]["p1"]["live_zone"] = json!([
        card("L1", "PL!N-sd1-025-SD", json!({"card_type_en": "Live"})),
        card("L2", "PL!N-sd1-028-SD", json!({"card_type_en": "Live"})),
    ]);
    state["players"]["p1"]["hand"] =
        json!([card("f1", "PL!N-sd1-010-SD", json!({}))]);
    // Real deck so the yell count is observable in deck size afterwards:
    // 40 - 2 set draws - yell(10 with Karin grant / 8 without) - 1 turn draw.
    let deck: Vec<Value> = (0..40)
        .map(|i| card(&format!("d{i}"), "PL!N-sd1-010-SD", json!({})))
        .collect();
    state["players"]["p1"]["main_deck"] = json!(deck);
    state["players"]["p1"]["main_deck_count"] = json!(40);
    state["players"]["p2"]["stage"]["center"] =
        card("x1", "PL!N-sd1-010-SD", json!({}));
    state["players"]["p2"]["live_zone"] =
        json!([card("px", "PL!N-sd1-025-SD", json!({"card_type_en": "Live"}))]);

    let actions = json!([
        {"seat": "p1", "php_type": "end_live_set", "data": {}},
        {"seat": "p2", "php_type": "end_live_set", "data": {}},
        {"seat": "p1", "php_type": "resolve_prompt", "data": {"card_ids": ["a1", "k1", "L2"]}},
        {"seat": "p1", "php_type": "resolve_prompt", "data": {"choice": "yes", "pay": true}},
        {"seat": "p1", "php_type": "resolve_prompt", "data": {"choice": "yes", "discard_ids": ["f1"]}},
    ]);
    let our_main = vec!["PL!N-sd1-001-SD".to_string(); 60];
    let our_energy = vec!["LL-E-001-SD".to_string(); 12];
    let rep = rabuka_engine::game::llcg::replay_rust(
        &mut cache,
        &state,
        "p1",
        11,
        ("v15".to_string(), "v15".to_string()),
        actions.as_array().expect("actions"),
        &our_main,
        &our_energy,
        Some(&our_main),
        Some(&our_energy),
    );
    let trace = rep["trace"].as_array().expect("trace");
    let after_p2_confirm = trace
        .iter()
        .find(|t| t["idx"] == 1)
        .expect("trace after p2 end_live_set");
    // Post-live the timed mods have expired; the observable pin is the
    // yell itself: printed blade 7 + Ayumu grant 1 + Karin self 2 = 10
    // cards drawn (deck 40 - 10 yell = 30; preset-zone set draws are 0
    // and the turn-2 draw goes to p2 as new first attacker). If the
    // recorded discard is burned on the order re-prompt and the bot
    // fallback skips Karin's cost, yell is 8 and deck ends at 32.
    assert_eq!(
        after_p2_confirm["summary"]["p1"]["deck"], 30,
        "yell must draw 10 (Karin grant applied): {after_p2_confirm}"
    );
}

/// both_wr_member_to_empty_stage pick_wr: strongest affordable member.
#[test]
fn both_wr_pick_wr_returns_strongest_affordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "both_wr_member_to_empty_stage",
        "step": "pick_wr",
        "max_cost": 2,
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("c1", "PL!-pb1-018-R", json!({"cost": 1, "blade": 0})),
            card("c2", "PL!-pb1-018-R", json!({"cost": 2, "blade": 5})),
            card("c3", "PL!-pb1-018-R", json!({"cost": 9, "blade": 9})),
        ],
    });
    let out = pick_action(&mut cache, &req("T33", "p1", state));
    assert_eq!(out["data"]["card_id"], "c2", "strongest within max_cost: {out}");
}

/// both_wr_member_to_empty_stage pick_slot step: empty slot from slots.
#[test]
fn both_wr_pick_slot_returns_empty_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("s1", "PL!N-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "both_wr_member_to_empty_stage",
        "step": "pick_slot",
        "card_id": "c2",
        "slots": ["left", "right"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T34", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "first empty slot: {out}");
}

/// auto_yell_no_live_retry: accept the retry.
#[test]
fn auto_yell_retry_confirms_yes() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "auto_yell_no_live_retry",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T35", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "retry accepted: {out}");
}

/// optional_wr_to_deck_top pick step: Tier-4 sim mutation (WR->hand)
/// resolves and returns the candidate as card_id. (Equal-leaf
/// candidates tie to first-pick in the leaf scorer; single candidate
/// here pins the payload/sim path, not choice quality.)
#[test]
fn optional_wr_to_deck_top_returns_candidate() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] =
        json!([card("w1", "PL!N-sd1-006-SD", json!({}))]);
    state["pending_prompt"] = json!({
        "type": "optional_wr_to_deck_top",
        "step": "pick",
        "responder": "p1",
        "owner": "p1",
        "candidates": [card("w1", "PL!N-sd1-006-SD", json!({}))],
    });
    let out = pick_action(&mut cache, &req("T36", "p1", state));
    assert_eq!(out["data"]["card_id"], "w1", "candidate on deck top: {out}");
}

/// pick_member_grant_hearts fallback (no source/stage in fixture, so
/// genuine sim unavailable): strongest candidate as member_id
/// (handler's preferred key). Genuine-sim path pinned by
/// grant_hearts_genuine_sim_prefers_active_member.
#[test]
fn grant_hearts_returns_strongest_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_member_grant_hearts",
        "responder": "p1",
        "owner": "p1",
        "hearts": [{"color": "yellow", "count": 2}],
        "candidates": [
            card("wait1", "PL!N-sd1-004-SD", json!({"blade": 0})),
            card("act1", "PL!N-sd1-001-SD", json!({"blade": 5})),
        ],
    });
    let out = pick_action(&mut cache, &req("T37", "p1", state));
    assert_eq!(out["data"]["member_id"], "act1", "strongest candidate: {out}");
}

/// blade_per_discarded_pick_member: same measured leaf tie; generic
/// ranked pick stands (handler reads card_id).
#[test]
fn blade_per_discarded_returns_strongest_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "blade_per_discarded_pick_member",
        "discarded": 2,
        "ability": {"amount": 3},
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("wait1", "PL!N-sd1-004-SD", json!({"blade": 0})),
            card("act1", "PL!N-sd1-001-SD", json!({"blade": 5})),
        ],
    });
    let out = pick_action(&mut cache, &req("T38", "p1", state));
    assert_eq!(out["data"]["card_id"], "act1", "strongest candidate: {out}");
}

/// activate_energy_up_to: {choice: "<n>"} capped by waited energy.
#[test]
fn activate_energy_up_to_returns_capped_count_string() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "card_no": "LL-E-001-SD", "active": true},
        {"instance_id": "e2", "card_no": "LL-E-001-SD", "active": false},
        {"instance_id": "e3", "card_no": "LL-E-001-SD", "active": false},
    ]);
    state["pending_prompt"] = json!({
        "type": "activate_energy_up_to",
        "max": 6,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T39", "p1", state));
    assert_eq!(out["data"]["choice"], "2", "min(max, inactive): {out}");
}

/// activate_members_pick: strongest waited candidate activated
/// (leaf sim measured tied for activation; dict-score adapter).
#[test]
fn activate_members_pick_prefers_stronger() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["stage"]["center"] =
        card("weak", "PL!N-sd1-006-SD", json!({"in_wait": true, "blade": 0}));
    state["players"]["p1"]["stage"]["right"] =
        card("strong", "PL!N-sd1-012-SD", json!({"in_wait": true, "blade": 6}));
    state["pending_prompt"] = json!({
        "type": "activate_members_pick",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("weak", "PL!N-sd1-006-SD", json!({"in_wait": true, "blade": 0})),
            card("strong", "PL!N-sd1-012-SD", json!({"in_wait": true, "blade": 6})),
        ],
    });
    let out = pick_action(&mut cache, &req("T40", "p1", state));
    assert_eq!(out["data"]["member_id"], "strong", "activate stronger: {out}");
}

/// optional_pay_energy_on_enter: pay_cost 1 with exactly 1 active
/// Energy must be accepted (old hardcoded `active >= 2` declined it).
/// Handler: active >= prompt.pay_cost ?? ability.cost.
#[test]
fn pay_energy_on_enter_pays_at_exact_cost() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_energy_on_enter",
        "pay_cost": 1,
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T41", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "payable cost accepted: {out}");
}

/// optional_pay_energy_on_enter: pay_cost 3 with only 2 active must
/// decline (old `active >= 2` accepted and PHP threw "Need 3 active").
#[test]
fn pay_energy_on_enter_declines_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", true), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_energy_on_enter",
        "pay_cost": 3,
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T42", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable cost declined: {out}");
}

/// optional_pay_energy_if_baton: cost falls back to ability.cost
/// (handler default 1); 1 active pays.
#[test]
fn pay_energy_if_baton_uses_ability_cost() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false)]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_energy_if_baton",
        "ability": {"cost": 1},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T43", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "ability.cost payable: {out}");
}

/// pick_judge_success_live: place the highest-score eligible Live in
/// Success (handler reads {card_id}; CPU enrichment sorts by score desc).
#[test]
fn judge_success_live_picks_highest_score() {
    let mut cache = cache();
    let mut state = base_state("live_judge");
    state["players"]["p1"]["live_zone"] = json!([
        card("low", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
        card("high", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "pick_judge_success_live",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("low", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
            card("high", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        ],
    });
    let out = pick_action(&mut cache, &req("T44", "p1", state));
    assert_eq!(out["data"]["card_id"], "high", "max-score success Live: {out}");
}

/// pick_wr_leave_stage_add with pick_count 0: handler takes the
/// NO_CARD_NEEDED path (source leaves, nothing added) — must NOT send
/// a card_id.
#[test]
fn leave_stage_zero_pick_sends_no_card() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src1", "PL!N-sd1-001-SD", json!({}));
    state["players"]["p1"]["waiting_room"] =
        json!([card("w1", "PL!N-sd1-006-SD", json!({}))]);
    state["pending_prompt"] = json!({
        "type": "pick_wr_leave_stage_add",
        "pick_count": 0,
        "source_id": "src1",
        "source_slot": "center",
        "responder": "p1",
        "owner": "p1",
        "candidates": [card("w1", "PL!N-sd1-006-SD", json!({}))],
    });
    let out = pick_action(&mut cache, &req("T45", "p1", state));
    assert_eq!(
        out["data"],
        json!({}),
        "zero pick must send an empty payload (no card_id, no other field): {out}"
    );
}

/// pick_wr_leave_stage_add side effect: picking a high-score group Live
/// activates Energy (ability.activate_energy_if_score_min) — sim must
/// credit the activation over a blade-stronger Member.
#[test]
fn leave_stage_live_pick_credits_energy_activation() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src1", "PL!N-sd1-001-SD", json!({}));
    state["players"]["p1"]["waiting_room"] = json!([
        card("mem", "PL!N-sd1-006-SD", json!({"blade": 9, "score": 9})),
        card("liv", "PL!N-PB1-038-L", json!({
            "card_type_en": "Live", "score": 9, "blade": 0, "group": "Nijigasaki"
        })),
    ]);
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", false), energy("e2", false), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "pick_wr_leave_stage_add",
        "pick_count": 1,
        "source_id": "src1",
        "source_slot": "center",
        "ability": {
            "activate_energy_if_score_min": 5,
            "activate_energy_count": 2,
            "group": "Nijigasaki"
        },
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("mem", "PL!N-sd1-006-SD", json!({"blade": 9, "score": 9})),
            card("liv", "PL!N-PB1-038-L", json!({
                "card_type_en": "Live", "score": 9, "blade": 0, "group": "Nijigasaki"
            })),
        ],
    });
    let out = pick_action(&mut cache, &req("T46", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "liv",
        "energy-activating Live pick beats blade Member: {out}"
    );
}

/// optional_wait_up_to_group_live_score pick_members step: handler
/// reads {member_ids} only. With max_wait=1 the weakest contributor
/// is sacrificed for the live-score point; the strong member stays
/// active. (Tier-4 subset sim measured empty-return: Pass leaf does
/// not value the live-score mod at live-start.)
#[test]
fn wait_up_to_group_score_waits_free_member_only() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] =
        json!([card("src1", "PL!N-PB1-038-L", json!({"card_type_en": "Live"}))]);
    state["players"]["p1"]["stage"]["center"] =
        card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": []}));
    state["players"]["p1"]["stage"]["right"] =
        card("strong", "PL!N-sd1-012-SD", json!({"blade": 9}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_up_to_group_live_score",
        "step": "pick_members",
        "max_wait": 1,
        "score_per": 1,
        "source_id": "src1",
        "group": "Nijigasaki",
        "responder": "p1",
        "owner": "p1",
        "stage_members": [
            card("strong", "PL!N-sd1-012-SD", json!({"blade": 9})),
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": []})),
        ],
    });
    let out = pick_action(&mut cache, &req("T47", "p1", state));
    let ids: Vec<&str> = out["data"]["member_ids"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(ids.contains(&"weak"), "free member waited: {out}");
    assert!(!ids.contains(&"strong"), "strong member stays active: {out}");
}

/// optional_wr_live_deck_bottom: handler reads {card_id} (a WR Live to
/// bury on deck bottom), NOT discard_ids. Bury the weakest Live.
#[test]
fn wr_live_deck_bottom_buries_weakest_live() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["waiting_room"] = json!([
        card("strongliv", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        card("weakliv", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 2})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_wr_live_deck_bottom",
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
        "candidates": [
            card("strongliv", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
            card("weakliv", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 2})),
        ],
    });
    let out = pick_action(&mut cache, &req("T48", "p1", state));
    assert_eq!(out["data"]["card_id"], "weakliv", "bury weakest Live: {out}");
}

/// sbp5_draw_deck_bottom: handler reads {discard_ids} exactly
/// bottom_count hand cards onto deck bottom — cheapest first.
#[test]
fn sbp5_draw_deck_bottom_sends_cheapest_discard_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp5_draw_deck_bottom",
        "bottom_count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T49", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest hand card to deck bottom: {out}"
    );
}

/// live_success_pick_yell_live: chosen Yell Live goes to hand — take
/// the highest-score candidate (was: first in list order).
#[test]
fn yell_live_picks_highest_score() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "live_success_pick_yell_live",
        "responder": "p1",
        "owner": "p1",
        "candidates": [
            card("ylow", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 2})),
            card("yhigh", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        ],
    });
    let out = pick_action(&mut cache, &req("T50", "p1", state));
    assert_eq!(out["data"]["card_id"], "yhigh", "best Yell Live to hand: {out}");
}

/// optional_live_start + optional_discard_same_group: discard_ids
/// must share one group (handler validateSameGroupDiscard throws on
/// mixed). Only the Aqours pair qualifies here.
#[test]
fn optional_live_start_same_group_discards_one_group() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["hand"] = json!([
        card("n1", "PL!N-sd1-001-SD", json!({"group": "Nijigasaki", "blade": 0})),
        card("a1", "PL!S-sd1-001-SD", json!({"group": "Aqours", "blade": 0})),
        card("a2", "PL!S-sd1-002-SD", json!({"group": "Aqours", "blade": 1})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "discard_count": 2,
        "max_discard": 0,
        "ability": {"type": "optional_discard_same_group", "discard": 2},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T51", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "same-group payable: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["a1", "a2"]),
        "one group only (Aqours pair): {out}"
    );
}

/// optional_live_start + optional_discard_named: discard must be a
/// named match, not the cheapest hand card.
#[test]
fn optional_live_start_named_discards_matching_card() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["hand"] = json!([
        card("x1", "PL!-sd1-001-SD", json!({"name_en": "Honoka Kosaka", "blade": 0})),
        card("k1", "PL!N-sd1-012-SD", json!({"name_en": "Karin Asaka", "blade": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "discard_count": 1,
        "max_discard": 1,
        "ability": {"type": "optional_discard_named", "names": ["Karin Asaka"]},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T52", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["k1"]),
        "named match discarded: {out}"
    );
}

/// optional_live_start + optional_pay_energy: decline when active
/// Energy cannot pay pay_cost (handler would throw inside resolve).
#[test]
fn optional_live_start_pay_declines_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", true), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "needs_pay": true,
        "pay_cost": 3,
        "discard_count": 0,
        "max_discard": 0,
        "ability": {"type": "optional_pay_energy", "cost": 3},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T53", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable pay declined: {out}");
}

/// optional_live_start exact discard: decline when hand cannot cover
/// the exact count (handler throws "Must select exactly N").
#[test]
fn optional_live_start_declines_when_exact_discard_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    // base hand has 2 cards; need exact 3.
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "discard_count": 3,
        "max_discard": 0,
        "ability": {"type": "optional_discard_prompt", "discard": 3},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T54", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "exact discard unaffordable: {out}");
}

/// optional_live_start + optional_pay_energy affordable: yes + pay.
#[test]
fn optional_live_start_pay_affordable_confirms() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "optional_live_start",
        "needs_pay": true,
        "pay_cost": 2,
        "discard_count": 0,
        "max_discard": 0,
        "ability": {"type": "optional_pay_energy", "cost": 2},
        "responder": "p1",
        "owner": "p1",
        "choices": ["yes", "no"],
    });
    let out = pick_action(&mut cache, &req("T55", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "affordable pay accepted: {out}");
    assert_eq!(out["data"]["pay"], true, "pay confirmed: {out}");
}

/// ssd1_reveal_group_deck confirm step: accept (opens pick_hand).
#[test]
fn ssd1_reveal_confirm_says_yes() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "ssd1_reveal_group_deck",
        "step": "confirm",
        "choices": ["yes", "no"],
        "candidates": [card("h1", "PL!S-sd1-001-SD", json!({}))],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T56", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm accepted: {out}");
}

/// ssd1_reveal_group_deck pick_hand step: reveal the WEAKEST group
/// card (it then goes to deck bottom; strongest stays in hand).
#[test]
fn ssd1_reveal_pick_hand_chooses_weakest() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "ssd1_reveal_group_deck",
        "step": "pick_hand",
        "choices": ["yes", "no"],
        "candidates": [
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T57", "p1", state));
    assert_eq!(out["data"]["card_id"], "weak", "reveal weakest: {out}");
}

/// ssd1_reveal_group_deck deck_pos step: explicit {choice:"bottom"}
/// (stale candidates from the confirm merge must not divert to a
/// card pick).
#[test]
fn ssd1_reveal_deck_pos_says_bottom() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "ssd1_reveal_group_deck",
        "step": "deck_pos",
        "choices": ["top", "bottom"],
        "revealed_id": "weak",
        "candidates": [card("weak", "PL!S-sd1-006-SD", json!({}))],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T58", "p1", state));
    assert_eq!(out["data"]["choice"], "bottom", "deck bottom: {out}");
}

/// ssd1_play_wr_empty pick_wr: strongest eligible WR member as
/// {card_id} — also after a card_id rejection (handler ignores
/// card_ids, so the generic rotation payload loops).
#[test]
fn ssd1_play_wr_pick_wr_stays_card_id_after_rejection() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "ssd1_play_wr_empty",
        "step": "pick_wr",
        "slots": ["center"],
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T59", "p1", state.clone()));
    assert_eq!(out["data"]["card_id"], "strong", "strongest WR member: {out}");

    // Rejection rotation: strongest refused -> next candidate, still card_id.
    let mut req2 = req(
        "T59",
        "p1",
        {
            let mut s2 = base_state("main_first");
            s2["players"]["p1"]["waiting_room"] = state["players"]["p1"]["waiting_room"].clone();
            s2["pending_prompt"] = state["pending_prompt"].clone();
            s2
        },
    );
    req2.feedback = Some(json!({
        "failed_type": "resolve_prompt",
        "failed_card_id": "strong",
        "failed_data_keys": ["card_id"],
    }));
    let out2 = pick_action(&mut cache, &req2);
    assert_eq!(
        out2["data"]["card_id"], "weak",
        "rotation stays on card_id: {out2}"
    );
}

/// ssd1_play_wr_empty pick_slot: first empty slot from prompt.slots.
#[test]
fn ssd1_play_wr_pick_slot_first_empty() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src1", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "ssd1_play_wr_empty",
        "step": "pick_slot",
        "card_id": "wr1",
        "slots": ["left", "right"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T60", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "first empty slot: {out}");
}

/// ssd1_play_wr_empty pay variant: skip when active Energy cannot
/// cover pay_cost (handler would throw "Need $cost active Energy"
/// at pick_slot; pick_wr offers a clean skip).
#[test]
fn ssd1_play_wr_skips_when_pay_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "ssd1_play_wr_empty",
        "step": "pick_wr",
        "pay_cost": 3,
        "slots": ["center"],
        "candidates": [card("wr1", "PL!S-sd1-006-SD", json!({}))],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T61", "p1", state));
    assert_eq!(out["data"]["choice"], "skip", "unaffordable pay skipped: {out}");
}

/// optional_success_live_swap confirm: swap only on score gain
/// (best hand Live > weakest Success Live). Gain case accepts.
#[test]
fn success_live_swap_confirm_accepts_on_gain() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["hand"] = json!([
        card("hl9", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
    ]);
    state["players"]["p1"]["success_lives"] = json!([
        card("s3", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_success_live_swap",
        "step": "confirm",
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T62", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "gainful swap accepted: {out}");
}

/// optional_success_live_swap confirm: no gain (best hand Live
/// outscored by the only Success Live) must decline — generic
/// always-yes would trade down.
#[test]
fn success_live_swap_confirm_declines_without_gain() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["hand"] = json!([
        card("hl3", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
    ]);
    state["players"]["p1"]["success_lives"] = json!([
        card("s9", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_success_live_swap",
        "step": "confirm",
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T63", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "non-gainful swap declined: {out}");
}

/// optional_success_live_swap pick_hand_live: reveal the
/// highest-score hand Live (it enters Success).
#[test]
fn success_live_swap_pick_hand_live_highest_score() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "optional_success_live_swap",
        "step": "pick_hand_live",
        "candidates": [
            card("hlow", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
            card("hhigh", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T64", "p1", state));
    assert_eq!(out["data"]["card_id"], "hhigh", "best hand Live into Success: {out}");
}

/// choose_heart_other_member: deficit color vs set lives (pink
/// needed, none supplied) — via the shared choose_heart* branch.
#[test]
fn choose_heart_other_member_picks_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!N-PB1-038-L", json!({
            "card_type_en": "Live",
            "required_hearts": [{"color": "pink", "count": 2}],
        })),
    ]);
    state["pending_prompt"] = json!({
        "type": "choose_heart_other_member",
        "choices": ["yellow", "pink"],
        "ability": {"heart_choices": ["yellow", "pink"], "heart_count": 1},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T65", "p1", state));
    assert_eq!(out["data"]["choice"], "pink", "deficit color: {out}");
}

/// Tier-4 genuine simulation for pick_member_grant_hearts: execute
/// the source activation in the Rust clone to its pending Choice and
/// let the bot score the native choice actions. Granting to the
/// ACTIVE weak member beats the waited strong one (dict blade says
/// the opposite — the generic adapter's pick).
#[test]
fn grant_hearts_genuine_sim_prefers_active_member() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!N-PR-036-PR", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("strongwait", "PL!N-sd1-012-SD", json!({"blade": 9, "in_wait": true}));
    state["players"]["p1"]["stage"]["left"] =
        card("weakact", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [{"color": "yellow", "count": 1}]}));
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!N-sd1-026-SD", json!({"card_type_en": "Live"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "pick_member_grant_hearts",
        "source_id": "src0",
        "hearts": [{"color": "yellow", "count": 1}],
        "ability": {"type": "pick_member_grant_hearts", "exclude_self": true, "hearts": [{"color": "yellow", "count": 1}]},
        "candidates": [
            card("strongwait", "PL!N-sd1-012-SD", json!({"blade": 9, "in_wait": true})),
            card("weakact", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [{"color": "yellow", "count": 1}]})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T66", "p1", state));
    assert_eq!(
        out["data"]["member_id"], "weakact",
        "genuine sim grants the active member: {out}"
    );
}

/// pick_member_grant_hearts single candidate: payload is member_id
/// (handler's preferred key), regardless of sim path.
#[test]
fn grant_hearts_single_candidate_returns_member_id() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!N-PR-036-PR", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("only", "PL!N-sd1-006-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "pick_member_grant_hearts",
        "source_id": "src0",
        "hearts": [{"color": "yellow", "count": 1}],
        "ability": {"type": "pick_member_grant_hearts", "exclude_self": true},
        "candidates": [card("only", "PL!N-sd1-006-SD", json!({}))],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T67", "p1", state));
    assert_eq!(out["data"]["member_id"], "only", "single candidate: {out}");
}

/// blade_per_discarded_pick_member genuine sim
/// (PL!HS-sd1-020-SD live-start: discard up to 3 Hasunosora hand
/// members, chosen stage member gains +1 Blade per discarded):
/// clone live-start scan drains discard choices, then the native
/// blade-target choice (engine emission fixed in target.rs for
/// non-member sources) — bot picks the ACTIVE weak member over the
/// waited dict-strong one.
#[test]
fn blade_per_discarded_genuine_sim_picks_active_member() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("srcL", "PL!HS-sd1-020-SD", json!({"card_type_en": "Live"})),
    ]);
    state["players"]["p1"]["stage"]["right"] =
        card("strongwait", "PL!HS-sd1-006-SD", json!({"blade": 9, "in_wait": true}));
    state["players"]["p1"]["stage"]["left"] =
        card("weakact", "PL!HS-sd1-001-SD", json!({"blade": 0}));
    state["players"]["p1"]["hand"] = json!([
        card("hd1", "PL!HS-sd1-003-SD", json!({})),
        card("hd2", "PL!HS-sd1-003-SD", json!({})),
        card("hd3", "PL!HS-sd1-003-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "blade_per_discarded_pick_member",
        "source_id": "srcL",
        "discarded": 2,
        "ability": {"type": "blade_per_discarded_pick_member", "amount": 1, "group": "Hasunosora"},
        "candidates": [
            card("strongwait", "PL!HS-sd1-006-SD", json!({"blade": 9, "in_wait": true})),
            card("weakact", "PL!HS-sd1-001-SD", json!({"blade": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T68", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "weakact",
        "genuine sim blades the active member: {out}"
    );
}

/// optional_formation_change_group confirm step: accept (opens the
/// per-member assign steps; generic yes/no path).
#[test]
fn formation_change_confirm_says_yes() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "optional_formation_change_group",
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T69", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm accepted: {out}");
}

/// optional_formation_change_group assign step: keep the queued
/// member in its current area when available (handler removes the
/// chosen slot from target_slots itself).
#[test]
fn formation_change_assign_keeps_current_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "optional_formation_change_group",
        "step": "assign",
        "assign_index": 0,
        "target_slots": ["left", "center", "right"],
        "assign_queue": [
            card("m1", "PL!N-sd1-001-SD", json!({"slot": "center", "from_slot": "center"})),
            card("m2", "PL!N-sd1-002-SD", json!({"slot": "left", "from_slot": "left"})),
        ],
        "current_member_id": "m1",
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T70", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "keep current area: {out}");
}

/// Tier-4 genuine simulation for activate_members_pick (Honoka
/// PL!-bp3-001 live-start: activate up to 1 waited member): clone
/// live-start scan, bot scores the native activate-target choice.
/// DB-strong candA (sd1-012, dict blade 0) must beat dict-strong
/// candB (sd1-006, dict blade 9) — the dict adapter's pick.
#[test]
fn activate_members_genuine_sim_prefers_db_stronger() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!-bp3-001-R", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("candA", "PL!N-sd1-012-SD", json!({"blade": 0, "in_wait": true}));
    state["players"]["p1"]["stage"]["left"] =
        card("candB", "PL!N-sd1-006-SD", json!({"blade": 9, "in_wait": true}));
    state["pending_prompt"] = json!({
        "type": "activate_members_pick",
        "source_id": "src0",
        "ability_index": 1,
        "max": 1,
        "up_to": true,
        "ability": {"type": "activate_members", "max": 1, "up_to": true},
        "candidates": [
            card("candB", "PL!N-sd1-006-SD", json!({"blade": 9, "in_wait": true})),
            card("candA", "PL!N-sd1-012-SD", json!({"blade": 0, "in_wait": true})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T71", "p1", state));
    assert_eq!(
        out["data"]["member_id"], "candA",
        "genuine sim activates DB-stronger member: {out}"
    );
}

/// Tier-4 genuine simulation for activate_wr_member_pick
/// (Shizuku PL!N-bp3-003 on-enter: activate a WR member's enter
/// ability): clone debut scan, bot scores the native WR-pick
/// choice. Dict adapter picks candB (dict blade 9); genuine bot
/// scoring on DB effects must differ (candA).
#[test]
fn activate_wr_member_genuine_sim_picks_by_db_value() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!N-bp3-003-R", json!({}));
    state["players"]["p1"]["waiting_room"] = json!([
        card("candA", "PL!N-sd1-013-SD", json!({"blade": 0})),
        card("candB", "PL!N-sd1-021-SD", json!({"blade": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "activate_wr_member_pick",
        "step": "pick_member",
        "source_id": "src0",
        "ability": {"type": "activate_wr_member_ability", "group": "Nijigasaki", "max_cost": 4, "enter_only": true},
        "candidates": [
            card("candB", "PL!N-sd1-021-SD", json!({"blade": 9})),
            card("candA", "PL!N-sd1-013-SD", json!({"blade": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T72", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "candA",
        "genuine sim activates DB-valued member: {out}"
    );
}

/// activate_wr_member_pick pick_discard step: exact discard_count
/// cheapest hand cards as {discard_ids} (handler rejects card_id).
#[test]
fn activate_wr_member_pick_discard_sends_discard_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "activate_wr_member_pick",
        "step": "pick_discard",
        "wr_member_id": "wr1",
        "ability_index": 0,
        "discard_count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T73", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "exact discard paid cheapest: {out}"
    );
}

/// Tier-4 genuine simulation for on_enter_blade_self_and_pick_group
/// (Natsumi PL!SP-sd2-020-SD2 live-start, 7+ Energy: self + 1 other
/// Liella! member gains Blade): clone live-start scan emits the
/// native "receive 1 blade" SelectCard; bot scores it (Performance
/// leaf ties here → first action, candB/slot left — same end pick as
/// the dict adapter in this fixture, but reached via the genuine
/// pending choice, diag-verified). Pins instance→slot mapping.
#[test]
fn blade_self_pick_genuine_sim_maps_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] = json!([
        energy("e1", true), energy("e2", true), energy("e3", true),
        energy("e4", true), energy("e5", true), energy("e6", true),
        energy("e7", true),
    ]);
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!SP-sd2-020-SD2", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("candA", "PL!SP-sd1-001-SD", json!({"blade": 0, "slot": "right"}));
    state["players"]["p1"]["stage"]["left"] =
        card("candB", "PL!SP-sd1-006-SD", json!({"blade": 9, "slot": "left"}));
    state["pending_prompt"] = json!({
        "type": "on_enter_blade_self_and_pick_group",
        "amount": 1,
        "ability": {"type": "on_enter_blade_self_and_pick_group", "group": "Superstar", "min_energy": 7, "amount": 1},
        "candidates": [
            card("candB", "PL!SP-sd1-006-SD", json!({"blade": 9, "slot": "left"})),
            card("candA", "PL!SP-sd1-001-SD", json!({"blade": 0, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T74", "p1", state));
    assert_eq!(
        out["data"]["slot"], "left",
        "genuine sim bot pick mapped to slot: {out}"
    );
}

/// Tier-4 genuine simulation for hs_leave_play_wr_slot (Sayaka
/// PL!HS-bp1-002 activated: pay, leave Stage, play a cost<=5
/// Hasunosora WR member): clone-execute the source activation, bot
/// scores the native WR-pick choice. DB-strong candA (PR-038 blade3,
/// dict blade 0) must beat dict-strong candB (PR-014 blade1, dict 9).
#[test]
fn hs_leave_wr_genuine_sim_prefers_db_stronger() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!HS-bp1-002-R", json!({}));
    state["players"]["p1"]["waiting_room"] = json!([
        card("candA", "PL!HS-PR-038-PR", json!({"blade": 0})),
        card("candB", "PL!HS-PR-014-PR", json!({"blade": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "hs_leave_play_wr_slot",
        "step": "pick",
        "source_id": "src0",
        "source_slot": "center",
        "ability_index": 0,
        "cost_prepaid": true,
        "wr_pick_cfg": {"filter": "member", "group": "Hasunosora", "max_cost": 5},
        "ability": {"type": "pay_leave_stage_play_wr_member", "group": "Hasunosora", "max_cost": 5},
        "candidates": [
            card("candB", "PL!HS-PR-014-PR", json!({"blade": 9})),
            card("candA", "PL!HS-PR-038-PR", json!({"blade": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T75", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "candA",
        "genuine sim plays DB-stronger WR member: {out}"
    );
}

/// activated_swap_area_pick: {choice:"<slot>"} only (handler reads
/// $choice, throws otherwise). Empty destination preferred.
#[test]
fn activated_swap_area_pick_prefers_empty_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("src0", "PL!N-sd1-001-SD", json!({}));
    state["players"]["p1"]["stage"]["center"] =
        card("occ", "PL!N-sd1-012-SD", json!({"blade": 9}));
    state["pending_prompt"] = json!({
        "type": "activated_swap_area_pick",
        "source_id": "src0",
        "source_slot": "left",
        "choices": ["center", "right"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T76", "p1", state));
    assert_eq!(out["data"]["choice"], "right", "empty slot chosen: {out}");
}

/// activated_swap_area_pick with both destinations occupied: swap
/// with the WEAKEST occupant (generic center-first would swap with
/// the strong center member).
#[test]
fn activated_swap_area_pick_swaps_weakest_occupant() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("src0", "PL!N-sd1-001-SD", json!({}));
    state["players"]["p1"]["stage"]["center"] =
        card("strongocc", "PL!N-sd1-012-SD", json!({"blade": 9, "cost": 9}));
    state["players"]["p1"]["stage"]["right"] =
        card("weakocc", "PL!N-sd1-006-SD", json!({"blade": 0, "cost": 2}));
    state["pending_prompt"] = json!({
        "type": "activated_swap_area_pick",
        "source_id": "src0",
        "source_slot": "left",
        "choices": ["center", "right"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T77", "p1", state));
    assert_eq!(out["data"]["choice"], "right", "weakest occupant swapped: {out}");
}

/// auto_on_ally_wait_activate_blade discard step: exact
/// discard_count cheapest hand card as {discard_ids}.
#[test]
fn ally_wait_discard_step_sends_exact_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "auto_on_ally_wait_activate_blade",
        "step": "discard",
        "waited_id": "w1",
        "discard_count": 1,
        "amount": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T78", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "exact discard paid cheapest: {out}"
    );
}

/// auto_on_ally_wait_activate_blade confirm step: accept (generic
/// yes/no; handler itself closes the prompt when hand < need).
#[test]
fn ally_wait_confirm_says_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "auto_on_ally_wait_activate_blade",
        "choices": ["yes", "no"],
        "discard_count": 1,
        "waited_candidates": [
            card("w1", "PL!N-sd1-001-SD", json!({"blade": 1, "slot": "left"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T79", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm accepted: {out}");
}

/// blade_per_discarded fallback scoring: ACTIVE members first
/// (blade on a waited member contributes nothing this live), then
/// blade_hearts matching live needs, then dict strength. Waited
/// dict-strong (blade 9) and plain active (blade 0) both lose to the
/// active blue-blade-heart member when the set live needs blue.
#[test]
fn blade_per_discarded_fallback_prefers_active_need_match() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!HS-sd1-020-SD", json!({
            "card_type_en": "Live",
            "required_hearts": [{"color": "blue", "count": 2}],
        })),
    ]);
    state["players"]["p1"]["stage"]["center"] =
        card("srcL", "PL!HS-sd1-020-SD", json!({"card_type_en": "Live"}));
    state["pending_prompt"] = json!({
        "type": "blade_per_discarded_pick_member",
        "source_id": "srcL",
        "discarded": 2,
        "ability": {"type": "blade_per_discarded_pick_member", "amount": 1, "group": "Hasunosora"},
        "candidates": [
            card("waitstrong", "PL!HS-sd1-006-SD", json!({"blade": 9, "in_wait": true})),
            card("plainactive", "PL!HS-sd1-001-SD", json!({"blade": 0})),
            card("bluehearts", "PL!HS-sd1-003-SD", json!({"blade": 0, "blade_hearts": ["blue"]})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T80", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "bluehearts",
        "active need-matching member gets the blade: {out}"
    );
}

/// live_start_pay_or_discard: pay when affordable (handler reads
/// {choice:"pay"}; generic discard path sends no choice -> throws).
#[test]
fn pay_or_discard_pays_when_affordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "live_start_pay_or_discard",
        "choices": ["pay", "discard"],
        "pay_cost": 2,
        "discard_count": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T81", "p1", state));
    assert_eq!(out["data"]["choice"], "pay", "pay branch: {out}");
}

/// live_start_pay_or_discard unaffordable: discard exact count
/// cheapest-first with {choice:"discard"}.
#[test]
fn pay_or_discard_discards_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hmid", "PL!N-sd1-002-SD", json!({"blade": 1})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "live_start_pay_or_discard",
        "choices": ["pay", "discard"],
        "pay_cost": 2,
        "discard_count": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T82", "p1", state));
    assert_eq!(out["data"]["choice"], "discard", "discard branch: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak", "hmid"]),
        "cheapest two discarded: {out}"
    );
}

/// live_start_unless_discard_return_energy: return 1 Energy when
/// the zone has any (handler reads {choice:"return_energy"}).
#[test]
fn unless_discard_returns_energy_when_available() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "live_start_unless_discard_return_energy",
        "choices": ["discard", "return_energy", "skip"],
        "discard_count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T83", "p1", state));
    assert_eq!(
        out["data"]["choice"], "return_energy",
        "energy returned instead of discarding: {out}"
    );
}

/// live_start_unless_discard_return_energy with empty energy zone:
/// fall through to exact discard.
#[test]
fn unless_discard_discards_when_no_energy() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] = json!([]);
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "live_start_unless_discard_return_energy",
        "choices": ["discard", "return_energy", "skip"],
        "discard_count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T84", "p1", state));
    assert_eq!(out["data"]["choice"], "discard", "discard branch: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discarded: {out}"
    );
}

/// opp_may_discard_or_modifier: discard weakest Live when holding
/// 2+ Lives (generic sends yes with no discard_ids -> handler throws).
#[test]
fn opp_may_discard_discards_weakest_live_when_two_held() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["hand"] = json!([
        card("m1", "PL!N-sd1-001-SD", json!({})),
        card("livehi", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        card("livela", "PL!N-PB1-038-L", json!({"card_type_en": "Live", "score": 3})),
    ]);
    state["pending_prompt"] = json!({
        "type": "opp_may_discard_or_modifier",
        "owner": "p1",
        "responder": "p2",
        "choices": ["yes", "no"],
        "ability": {"type": "opp_may_discard_or_modifier"},
    });
    let out = pick_action(&mut cache, &req("T81", "p2", state));
    assert_eq!(out["data"]["choice"], "yes", "discard branch: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["livela"]),
        "weakest Live discarded: {out}"
    );
}

/// opp_may_discard_or_modifier with a single Live held: decline
/// (take the +score modifier instead of losing the only Live).
#[test]
fn opp_may_discard_declines_with_single_live() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["hand"] = json!([
        card("livehi", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        card("m1", "PL!N-sd1-001-SD", json!({})),
        card("m2", "PL!N-sd1-002-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "opp_may_discard_or_modifier",
        "owner": "p1",
        "responder": "p2",
        "choices": ["yes", "no"],
        "ability": {"type": "opp_may_discard_or_modifier"},
    });
    let out = pick_action(&mut cache, &req("T82", "p2", state));
    assert_eq!(out["data"]["choice"], "no", "single Live kept: {out}");
}

/// reveal_live_opp_discard_or_blade: discard cheapest when holding
/// 3+ cards (generic sends no when hand<=3, or yes w/o ids).
#[test]
fn reveal_opp_discard_discards_cheapest_when_affordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hmid", "PL!N-sd1-002-SD", json!({"blade": 1})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "reveal_live_opp_discard_or_blade",
        "owner": "p1",
        "responder": "p2",
        "choices": ["yes", "no"],
        "ability": {"type": "reveal_live_opp_discard_or_blade", "blade_amount": 4},
    });
    let out = pick_action(&mut cache, &req("T83", "p2", state));
    assert_eq!(out["data"]["choice"], "yes", "discard branch: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discarded: {out}"
    );
}

/// reveal_live_opp_discard_or_blade with a single card held:
/// decline (keep the last card; opponent takes the blade).
#[test]
fn reveal_opp_discard_declines_with_single_card() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["hand"] =
        json!([card("only", "PL!N-sd1-006-SD", json!({}))]);
    state["pending_prompt"] = json!({
        "type": "reveal_live_opp_discard_or_blade",
        "owner": "p1",
        "responder": "p2",
        "choices": ["yes", "no"],
        "ability": {"type": "reveal_live_opp_discard_or_blade", "blade_amount": 4},
    });
    let out = pick_action(&mut cache, &req("T84", "p2", state));
    assert_eq!(out["data"]["choice"], "no", "last card kept: {out}");
}

/// look_top_optional_wr on own deck: mill a weak top member
/// (below hand average) into the WR.
#[test]
fn look_top_wr_mills_weak_own_top() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("h2", "PL!N-sd1-003-SD", json!({"blade": 5})),
    ]);
    state["pending_prompt"] = json!({
        "type": "look_top_optional_wr",
        "target": "p1",
        "top_card": card("topw", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        "looked_cards": [card("topw", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0}))],
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T85", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "weak top milled: {out}");
}

/// look_top_optional_wr on own deck: keep a strong top Live on top
/// (generic always-yes would mill it).
#[test]
fn look_top_wr_keeps_strong_own_top() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "look_top_optional_wr",
        "target": "p1",
        "top_card": card("toph", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        "looked_cards": [card("toph", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9}))],
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T86", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "strong top kept: {out}");
}

/// look_top_optional_wr on opponent deck: mill their strong top.
#[test]
fn look_top_wr_mills_strong_opponent_top() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "look_top_optional_wr",
        "target": "p2",
        "top_card": card("toph", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9})),
        "looked_cards": [card("toph", "PL!N-PB1-039-L", json!({"card_type_en": "Live", "score": 9}))],
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T87", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "opponent strong top milled: {out}");
}

/// live_start_edel_choice: creator only offers 'play' first when a
/// WR Edel Note member + empty slot exist — take it (generic
/// first-choice agrees; handler plays into first empty area).
#[test]
fn edel_choice_takes_play_when_offered() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "live_start_edel_choice",
        "choices": ["play", "reduce"],
        "ability": {"type": "live_start_edel_choice", "subunit": "Edel Note", "max_cost": 4},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T88", "p1", state));
    assert_eq!(out["data"]["choice"], "play", "play branch offered first: {out}");
}

/// live_start_edel_play_wr follow-up: strongest WR candidate as
/// {card_id} (handler validates subunit/member/max_cost).
#[test]
fn edel_play_wr_picks_strongest_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["waiting_room"] = json!([
        card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "live_start_edel_play_wr",
        "subunit": "Edel Note",
        "max_cost": 4,
        "pick_count": 1,
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T89", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest WR member: {out}");
}

/// mandatory_discard_group_branch: last discarded card's group
/// picks the branch (group -> look/reveal pick, else add live from
/// WR). Steer into the group branch even when that means discarding
/// the strong μ's card (it cycles back via deck refresh later).
#[test]
fn mandatory_group_branch_discards_group_card_last() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("musstrong", "PL!-sd1-001-SD", json!({"group": "μ's", "blade": 9, "score": 9})),
        card("nonmus", "PL!S-sd1-001-SD", json!({"group": "Aqours", "blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "mandatory_discard_group_branch",
        "discard_count": 1,
        "ability": {"type": "mandatory_discard_group_branch", "discard": 1, "group": "μ's"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T90", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["musstrong"]),
        "group branch steered: {out}"
    );
}

/// mandatory_discard_color_threshold_reveal5: exact discard count,
/// cheapest first (generic discard path agrees; pinned).
#[test]
fn mandatory_color_threshold_discards_exact_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "mandatory_discard_color_threshold_reveal5",
        "discard_count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T91", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "exact cheapest discard: {out}"
    );
}

/// live_success_pick_energy_or_member: take BOTH when offered
/// (energy->wait + member WR->hand); generic first-choice takes
/// energy only and loses the free member.
#[test]
fn live_success_pick_prefers_both() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "live_success_pick_energy_or_member",
        "can_both": true,
        "choices": ["energy", "member", "both", "skip"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T92", "p1", state));
    assert_eq!(out["data"]["choice"], "both", "free both taken: {out}");
}

/// live_success_pick_energy_or_member without both: member from WR
/// beats energy-to-wait when WR holds a member.
#[test]
fn live_success_pick_prefers_member_over_energy() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["waiting_room"] =
        json!([card("w1", "PL!N-sd1-001-SD", json!({}))]);
    state["pending_prompt"] = json!({
        "type": "live_success_pick_energy_or_member",
        "can_both": false,
        "choices": ["energy", "member", "skip"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T93", "p1", state));
    assert_eq!(out["data"]["choice"], "member", "member preferred: {out}");
}

/// live_success_choose_draw_or_energy_wait: draw (first choice,
/// generic agrees — pinned).
#[test]
fn live_success_draw_prefers_draw() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "live_success_choose_draw_or_energy_wait",
        "choices": ["draw", "energy"],
        "draw": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T94", "p1", state));
    assert_eq!(out["data"]["choice"], "draw", "draw taken: {out}");
}

/// sbp5_pick_yell_members: handler reads {card_ids} only, 1..max_pick.
/// Generic single-pick sends {card_id} when max_pick==1 -> throw.
#[test]
fn sbp5_pick_yell_members_max1_sends_card_ids() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "sbp5_pick_yell_members",
        "max_pick": 1,
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T95", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["strong"]),
        "card_ids even at max_pick=1: {out}"
    );
}

/// sbp5_pick_yell_members max_pick=2: two strongest as card_ids (pinned).
#[test]
fn sbp5_pick_yell_members_max2_sends_top_two() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "sbp5_pick_yell_members",
        "max_pick": 2,
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("mid", "PL!S-sd1-003-SD", json!({"blade": 3})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T96", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["strong", "mid"]),
        "top two yell members: {out}"
    );
}

/// pick_yell_member: strongest pre-filtered candidate as {card_id} (pinned).
#[test]
fn pick_yell_member_strongest_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "pick_yell_member",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T97", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest yell card: {out}");
}

/// wait_members_pick: wait the WEAKEST members (equal draw per
/// waited member) — generic first-N in stage order waits the strong
/// center member instead.
#[test]
fn wait_members_pick_waits_weakest_first() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "wait_members_pick",
        "max_members": 2,
        "draw_per": 1,
        "stage_members": [
            card("strong", "PL!N-sd1-012-SD", json!({"blade": 9, "slot": "center"})),
            card("weakA", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "slot": "left"})),
            card("weakB", "PL!N-sd1-003-SD", json!({"blade": 1, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T98", "p1", state));
    assert_eq!(
        out["data"]["member_ids"],
        json!(["weakA", "weakB"]),
        "weakest waited for equal draw: {out}"
    );
}

/// sbp6_swap_stage_wr_member confirm: yes carries exactly 1
/// cheapest discard (handler pays energy_cost itself, then requires
/// discard_ids count==1; generic yes sends none -> throw).
#[test]
fn sbp6_swap_confirm_discards_cheapest_when_affordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp6_swap_stage_wr_member",
        "step": "confirm",
        "choices": ["yes", "no"],
        "ability": {"type": "activated_swap_stage_wr_member", "energy_cost": 1, "cost_plus": 2, "group": "Sunshine"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T99", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "swap accepted: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discard paid: {out}"
    );
}

/// sbp6_swap_stage_wr_member confirm unaffordable: decline cleanly
/// (handler would throw "Need $cost active Energy").
#[test]
fn sbp6_swap_confirm_declines_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "sbp6_swap_stage_wr_member",
        "step": "confirm",
        "choices": ["yes", "no"],
        "ability": {"type": "activated_swap_stage_wr_member", "energy_cost": 3, "cost_plus": 2, "group": "Sunshine"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T100", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable swap declined: {out}");
}

/// sbp6_swap_pick_stage_member: strongest candidate {card_id} (pinned).
#[test]
fn sbp6_swap_pick_stage_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp6_swap_pick_stage_member",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T101", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest stage member: {out}");
}

/// sbp6_swap_pick_wr_member: strongest candidate {card_id} (pinned).
#[test]
fn sbp6_swap_pick_wr_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp6_swap_pick_wr_member",
        "target_slot": "center",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T102", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest WR member: {out}");
}

/// sbp6_leave_play_wr_slot confirm: accept when energy covers
/// ability.cost (handler pays at pick step and throws otherwise).
#[test]
fn sbp6_leave_confirm_affordable_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] =
        json!([card("w1", "PL!S-sd1-001-SD", json!({}))]);
    state["pending_prompt"] = json!({
        "type": "sbp6_leave_play_wr_slot",
        "choices": ["yes", "no"],
        "ability": {"type": "activated_leave_play_wr_same_slot", "cost": 2, "group": "Sunshine", "max_cost": 17},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T103", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "affordable swap accepted: {out}");
}

/// sbp6_leave_play_wr_slot confirm unaffordable: decline cleanly.
#[test]
fn sbp6_leave_confirm_declines_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["pending_prompt"] = json!({
        "type": "sbp6_leave_play_wr_slot",
        "choices": ["yes", "no"],
        "ability": {"type": "activated_leave_play_wr_same_slot", "cost": 2, "group": "Sunshine", "max_cost": 17},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T104", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable swap declined: {out}");
}

/// sbp6_leave_play_wr_slot pick step: genuine clone-execute the
/// activated ability (PL!S-bp6-008-R), bot scores the WR pick —
/// DB-strong candA beats dict-strong candB.
#[test]
fn sbp6_leave_pick_genuine_sim_prefers_db_stronger() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!S-bp6-008-R", json!({}));
    state["players"]["p1"]["waiting_room"] = json!([
        card("candA", "PL!S-sd1-001-SD", json!({"blade": 0})),
        card("candB", "PL!S-sd1-006-SD", json!({"blade": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp6_leave_play_wr_slot",
        "step": "pick",
        "source_id": "src0",
        "source_slot": "center",
        "ability_index": 0,
        "ability": {"type": "activated_leave_play_wr_same_slot", "cost": 2, "group": "Sunshine", "max_cost": 17},
        "candidates": [
            card("candB", "PL!S-sd1-006-SD", json!({"blade": 9})),
            card("candA", "PL!S-sd1-001-SD", json!({"blade": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T105", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "candA",
        "genuine sim plays DB-stronger WR member: {out}"
    );
}

/// spbp2_discard_liella_choice pick_hand: must discard a GROUP
/// card (handler throws otherwise) — cheapest group card, not the
/// strongest hand card overall.
#[test]
fn spbp2_liella_pick_hand_discards_cheapest_group_card() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("nongroup", "PL!N-sd1-012-SD", json!({"group": "Nijigasaki", "blade": 9, "score": 9})),
        card("groupweak", "PL!SP-sd1-006-SD", json!({"group": "Superstar", "blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp2_discard_liella_choice",
        "step": "pick_hand",
        "group": "Superstar",
        "choices": [],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T106", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "groupweak",
        "cheapest group card discarded: {out}"
    );
}

/// spbp2_discard_liella_choice choose step: take BOTH when offered
/// (energy + hearts free upgrade for no-blade-hearts discards).
#[test]
fn spbp2_liella_choose_takes_both() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("other", "PL!SP-sd1-001-SD", json!({"group": "Superstar"}));
    state["pending_prompt"] = json!({
        "type": "spbp2_discard_liella_choice",
        "step": "choose",
        "group": "Superstar",
        "choices": ["energy", "hearts", "both"],
        "no_blade_member": true,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T107", "p1", state));
    assert_eq!(out["data"]["choice"], "both", "both taken: {out}");
}

/// spbp2_discard_liella_choice choose without both: hearts (other
/// group member present) beats energy-to-wait.
#[test]
fn spbp2_liella_choose_prefers_hearts_with_recipient() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("other", "PL!SP-sd1-001-SD", json!({"group": "Superstar"}));
    state["pending_prompt"] = json!({
        "type": "spbp2_discard_liella_choice",
        "step": "choose",
        "group": "Superstar",
        "choices": ["energy", "hearts"],
        "no_blade_member": false,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T108", "p1", state));
    assert_eq!(out["data"]["choice"], "hearts", "hearts preferred: {out}");
}

/// spbp2_discard_liella_choice pick_member: strongest candidate's
/// slot ({slot} payload; generic agrees — pinned).
#[test]
fn spbp2_liella_pick_member_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp2_discard_liella_choice",
        "step": "pick_member",
        "group": "Superstar",
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!SP-sd1-001-SD", json!({"blade": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T109", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest member slot: {out}");
}

/// sbp6_live_start_pay_member_score pay step: energy when
/// affordable (generic first-choice agrees; pinned).
#[test]
fn sbp6_pay_member_score_pays_energy_when_affordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "sbp6_live_start_pay_member_score",
        "step": "pay",
        "choices": ["energy", "discard"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T110", "p1", state));
    assert_eq!(out["data"]["choice"], "energy", "energy paid: {out}");
}

/// sbp6 pay step unaffordable: discard exactly 2 cheapest
/// (generic energy pick throws "Need 2 Energy").
#[test]
fn sbp6_pay_member_score_discards_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", false), energy("e3", false)]);
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hmid", "PL!S-sd1-002-SD", json!({"blade": 1})),
        card("hweak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp6_live_start_pay_member_score",
        "step": "pay",
        "choices": ["energy", "discard"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T111", "p1", state));
    assert_eq!(out["data"]["choice"], "discard", "discard branch: {out}");
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak", "hmid"]),
        "cheapest two discarded: {out}"
    );
}

/// sbp6_pick_members_live_score max_pick=1: always {card_ids}
/// (generic single-pick sends {card_id} -> handler reads card_ids).
#[test]
fn sbp6_pick_members_max1_sends_card_ids() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "sbp6_pick_members_live_score",
        "max_pick": 1,
        "score_amount": 1,
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T112", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["strong"]),
        "card_ids even at max_pick=1: {out}"
    );
}

/// wait_pick_member_grant_live_score: wait+score the weakest ACTIVE
/// member by slot (handler reads {slot} only and requires active;
/// generic sends waited-strongest's card).
#[test]
fn wait_grant_live_score_picks_weakest_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "wait_pick_member_grant_live_score",
        "amount": 1,
        "candidates": [
            card("waitstrong", "PL!N-sd1-012-SD", json!({"blade": 9, "in_wait": true, "slot": "left"})),
            card("weakact", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T113", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "weakest active slot: {out}");
}

/// sbp6_live_wr_deck_position: deck top is the default-good home
/// for the cycled Live (generic first-choice agrees; pinned).
#[test]
fn sbp6_live_wr_deck_position_takes_top() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "sbp6_live_wr_deck_position",
        "choices": ["top", "bottom", "skip"],
        "live_id": "lv1",
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T114", "p1", state));
    assert_eq!(out["data"]["choice"], "top", "deck top chosen: {out}");
}

/// sbp6_live_zone_deck_top_hearts: yes must carry {card_id} of the
/// weakest candidate Live (generic yes sends no card_id -> effect
/// silently wasted, no bonus hearts).
#[test]
fn sbp6_live_zone_hearts_picks_weakest_live() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("stronglv", "PL!S-pb1-039-L", json!({"card_type_en": "Live", "score": 9})),
        card("weaklv", "PL!S-pb1-038-L", json!({"card_type_en": "Live", "score": 3})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp6_live_zone_deck_top_hearts",
        "choices": ["yes", "no"],
        "candidates": [
            card("stronglv", "PL!S-pb1-039-L", json!({"card_type_en": "Live", "score": 9})),
            card("weaklv", "PL!S-pb1-038-L", json!({"card_type_en": "Live", "score": 3})),
        ],
        "ability": {"type": "live_start_optional_live_zone_deck_top_hearts", "hearts": [{"color": "red", "count": 1}]},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T115", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "effect taken: {out}");
    assert_eq!(
        out["data"]["card_id"], "weaklv",
        "weakest live cycled to deck top: {out}"
    );
}

/// wait_swap_wr_member_center discard_hand step: exactly 1
/// cheapest discard as {discard_ids} (generic sends {card_id}).
#[test]
fn wait_swap_discard_hand_sends_cheapest_discard_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "wait_swap_wr_member_center",
        "step": "discard_hand",
        "source_slot": "center",
        "ability": {"type": "wait_swap_wr_member_center", "group": "Sunshine", "cost_bonus": 2},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T116", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discard paid: {out}"
    );
}

/// wait_swap_wr_member_center pick_stage_member: only the stage
/// member whose cost+bonus has a WR match is viable (handler
/// throws otherwise) — pick weakest viable by {slot}.
#[test]
fn wait_swap_pick_stage_only_viable_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] =
        json!([card("w1", "PL!S-sd1-003-SD", json!({"group": "Sunshine", "cost": 4}))]);
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!S-sd1-001-SD", json!({"group": "Sunshine"}));
    state["pending_prompt"] = json!({
        "type": "wait_swap_wr_member_center",
        "step": "pick_stage_member",
        "source_slot": "center",
        "ability": {"type": "wait_swap_wr_member_center", "group": "Sunshine", "cost_bonus": 2},
        "candidates": [
            card("strong", "PL!S-sd1-012-SD", json!({"group": "Sunshine", "blade": 9, "cost": 9, "slot": "right"})),
            card("weak", "PL!S-sd1-006-SD", json!({"group": "Sunshine", "blade": 0, "cost": 2, "slot": "left"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T117", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "only viable swap slot: {out}");
}

/// wait_swap_wr_member_center pick_wr_member: strongest
/// candidate {card_id} (pinned; generic agrees).
#[test]
fn wait_swap_pick_wr_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "wait_swap_wr_member_center",
        "step": "pick_wr_member",
        "target_slot": "left",
        "target_cost": 4,
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T118", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest WR member: {out}");
}

/// sbp6_pick_revealed_member: strongest candidate {card_id} (pinned).
#[test]
fn sbp6_pick_revealed_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp6_pick_revealed_member",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T119", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest revealed: {out}");
}

/// sbp6_wait_opp_side_member: wait opponent's strongest candidate
/// by {slot} (generic agrees; pinned).
#[test]
fn sbp6_wait_opp_side_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp6_wait_opp_side_member",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T120", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest opp slot: {out}");
}

/// pick_named_member_blade: strongest candidate slot (pinned).
#[test]
fn pick_named_member_blade_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_named_member_blade",
        "blade": 3,
        "candidates": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T121", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest named slot: {out}");
}

/// pick_member_cost_bonus: strongest candidate slot (pinned).
#[test]
fn pick_member_cost_bonus_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_member_cost_bonus",
        "cost_bonus": 5,
        "candidates": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T122", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest cost-bonus slot: {out}");
}

/// sbp6_yell_mill_extra_yell: yes must carry {card_ids} of the
/// mill candidates (handler caps at max_pick in pool order; generic
/// yes sends no ids -> throw).
#[test]
fn sbp6_yell_mill_sends_candidate_card_ids() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "sbp6_yell_mill_extra_yell",
        "max_pick": 2,
        "choices": ["yes", "no"],
        "candidates": [
            card("m1", "PL!S-sd1-001-SD", json!({})),
            card("m2", "PL!S-sd1-002-SD", json!({})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T123", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "mill accepted: {out}");
    assert_eq!(
        out["data"]["card_ids"],
        json!(["m1", "m2"]),
        "all mill candidates sent: {out}"
    );
}

/// auto_yell_mill_extra_yell (yell-pool variant): yes + all
/// candidate card_ids (handler caps at max_pick).
#[test]
fn auto_yell_mill_sends_candidate_card_ids() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "auto_yell_mill_extra_yell",
        "max_pick": 2,
        "choices": ["yes", "no"],
        "candidates": [
            card("y1", "PL!HS-sd1-001-SD", json!({})),
            card("y2", "PL!HS-sd1-002-SD", json!({})),
            card("y3", "PL!HS-sd1-003-SD", json!({})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T124", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "mill accepted: {out}");
    assert_eq!(
        out["data"]["card_ids"],
        json!(["y1", "y2", "y3"]),
        "all mill candidates sent (handler caps): {out}"
    );
}

/// auto_yell_mill_extra_yell from_hand variant: yes + hand Live
/// candidate ids (handler slices to max_pick=1).
#[test]
fn auto_yell_mill_from_hand_sends_live_ids() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["pending_prompt"] = json!({
        "type": "auto_yell_mill_extra_yell",
        "from_hand": true,
        "max_pick": 1,
        "choices": ["yes", "no"],
        "candidates": [
            card("l1", "PL!HS-sd1-020-SD", json!({"card_type_en": "Live"})),
            card("l2", "PL!HS-sd1-021-SD", json!({"card_type_en": "Live"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T125", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "discard accepted: {out}");
    assert_eq!(
        out["data"]["card_ids"],
        json!(["l1", "l2"]),
        "hand live candidates sent: {out}"
    );
}

/// spbp2_center_move_choose: generic first-choice blade (+2 Blade
/// to holder) is legal and defensible vs wait_opp/draw (pinned).
#[test]
fn spbp2_center_move_choose_takes_blade() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp2_center_move_choose",
        "choices": ["blade", "wait_opp", "draw"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T126", "p1", state));
    assert_eq!(out["data"]["choice"], "blade", "blade taken: {out}");
}

/// Tier-2 fidelity: stage-member `live_score_bonus` (PHP
/// grantMemberLiveScoreBonus) must translate into clone score
/// mods, like live_zone bonuses already do. Observable via the
/// outcome summary's score_mods total (stage 3 + live_zone 2).
#[test]
fn tier2_stage_live_score_bonus_translated() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"live_score_bonus": 3}));
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!N-sd1-026-SD", json!({"card_type_en": "Live", "live_score_bonus": 2})),
    ]);
    let out = rabuka_engine::game::llcg::outcome_summary(
        &mut cache,
        &req("T127", "p1", state),
    );
    assert_eq!(
        out["before"]["p1"]["score_mods"], 5,
        "stage+live score bonuses translated: {out}"
    );
}

/// spbp2_stack_wr_member: strongest WR candidate as {card_id}
/// (handler reads pick_id ?? card_id; pinned).
#[test]
fn spbp2_stack_wr_strongest_candidate() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp2_stack_wr_member",
        "source_slot": "center",
        "optional": true,
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T128", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest stacked: {out}");
}

/// spbp2_wait_self_opp_heart_gap confirm: accept (opens pick_self).
#[test]
fn spbp2_wait_self_confirm_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp2_wait_self_opp_heart_gap",
        "step": "confirm",
        "choices": ["yes", "no"],
        "self_candidates": [card("m1", "PL!SP-sd1-001-SD", json!({"slot": "left"}))],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T129", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm accepted: {out}");
}

/// spbp2_wait_self_opp_heart_gap pick_self: strongest candidate
/// slot ({slot} payload; generic agrees — pinned).
#[test]
fn spbp2_wait_self_pick_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp2_wait_self_opp_heart_gap",
        "step": "pick_self",
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!SP-sd1-001-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T130", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest self slot: {out}");
}

/// spbp5_wait_or_discard_activate choose step: wait self +
/// activate Energy (generic first-choice agrees; pinned).
#[test]
fn spbp5_wait_or_discard_choose_waits() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_wait_or_discard_activate",
        "step": "choose",
        "choices": ["wait", "discard"],
        "ability": {"type": "activated_wait_or_discard_activate", "discard": 1, "activate_count": 1},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T132", "p1", state));
    assert_eq!(out["data"]["choice"], "wait", "wait+activate chosen: {out}");
}

/// spbp5_wait_or_discard_activate discard step: exactly
/// ability.discard cheapest card (pinned).
#[test]
fn spbp5_wait_or_discard_step_discards_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!SP-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp5_wait_or_discard_activate",
        "step": "discard",
        "ability": {"type": "activated_wait_or_discard_activate", "discard": 1, "activate_count": 1},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T133", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discarded: {out}"
    );
}

/// spbp5_pay_energy_score: pay the largest affordable multiple of
/// per_energy (handler requires {energy_count} >= 1; generic
/// first-choice sends no count -> throw).
#[test]
fn spbp5_pay_energy_score_pays_largest_multiple() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["energy_zone"] = json!([
        energy("e1", true), energy("e2", true), energy("e3", true),
        energy("e4", true), energy("e5", true), energy("e6", false),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp5_pay_energy_score",
        "per_energy": 4,
        "amount": 1,
        "choices": ["pay", "skip"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T134", "p1", state));
    assert_eq!(out["data"]["choice"], "pay", "pay branch: {out}");
    assert_eq!(out["data"]["energy_count"], 4, "largest affordable multiple: {out}");
}

/// spbp5_pay_energy_score below one per_energy unit: skip (paying
/// would waste Energy for zero score).
#[test]
fn spbp5_pay_energy_score_skips_below_threshold() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["energy_zone"] =
        json!([energy("e1", true), energy("e2", true), energy("e3", true), energy("e4", false)]);
    state["pending_prompt"] = json!({
        "type": "spbp5_pay_energy_score",
        "per_energy": 4,
        "amount": 1,
        "choices": ["pay", "skip"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T135", "p1", state));
    assert_eq!(out["data"]["choice"], "skip", "below threshold skipped: {out}");
}

/// spbp5_energy_wait_opp_draw: decline when opponent draws
/// (generic always-yes gifts them cards for 1 energy to wait).
#[test]
fn spbp5_energy_wait_declines_when_opp_draws() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["energy_deck_count"] = json!(6);
    state["pending_prompt"] = json!({
        "type": "spbp5_energy_wait_opp_draw",
        "opp_draw": 1,
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T136", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "opp draw declined: {out}");
}

/// spbp5_energy_wait_opp_draw with opp_draw 0: free energy, take it.
#[test]
fn spbp5_energy_wait_takes_free_energy() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["energy_deck_count"] = json!(6);
    state["pending_prompt"] = json!({
        "type": "spbp5_energy_wait_opp_draw",
        "opp_draw": 0,
        "choices": ["yes", "no"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T137", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "free energy taken: {out}");
}

/// spbp5_wait_draw_discard step: exact cheapest discard (pinned).
#[test]
fn spbp5_wait_draw_discard_exact_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!SP-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hmid", "PL!SP-sd1-002-SD", json!({"blade": 1})),
        card("hweak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp5_wait_draw_discard",
        "step": "discard",
        "discard_count": 2,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T138", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak", "hmid"]),
        "cheapest two discarded: {out}"
    );
}

/// spbp5_subunit_blade_pick: strongest match candidate as
/// {card_id} (handler: skip sends all to WR; generic pick path
/// must not fall through to the skip string-choice).
#[test]
fn spbp5_subunit_blade_pick_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_subunit_blade_pick",
        "choices": ["skip", "pick_0", "pick_1"],
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T139", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest revealed: {out}");
}

/// spbp5_distinct_groups: strongest candidate {card_id} (pinned).
#[test]
fn spbp5_distinct_groups_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_distinct_groups",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T140", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest distinct: {out}");
}

/// spbp5_mill_swap_pick: swap with weakest occupant (generic
/// slot branch takes first choice = strong left occupant).
#[test]
fn spbp5_mill_swap_pick_weakest_occupant() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!SP-sd1-001-SD", json!({}));
    state["players"]["p1"]["stage"]["left"] =
        card("strongocc", "PL!SP-sd1-002-SD", json!({"blade": 9, "cost": 9}));
    state["players"]["p1"]["stage"]["right"] =
        card("weakocc", "PL!SP-sd1-006-SD", json!({"blade": 0, "cost": 2}));
    state["pending_prompt"] = json!({
        "type": "spbp5_mill_swap_pick",
        "source_id": "src0",
        "source_slot": "center",
        "choices": ["left", "right"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T141", "p1", state));
    assert_eq!(out["data"]["choice"], "right", "weakest occupant swapped: {out}");
}

/// spbp5_heart_choice_moved: deficit color for moved members
/// (generic takes first listed color pink blindly).
#[test]
fn spbp5_heart_choice_moved_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!SP-sd1-026-SD", json!({
            "card_type_en": "Live",
            "required_hearts": [{"color": "blue", "count": 2}],
        })),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp5_heart_choice_moved",
        "colors": ["pink", "yellow", "blue"],
        "choices": ["pink", "yellow", "blue"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T142", "p1", state));
    assert_eq!(out["data"]["choice"], "blue", "deficit color: {out}");
}

/// spbp5_repeat_mill_blade: yes to mill (generic agrees; pinned).
#[test]
fn spbp5_repeat_mill_says_yes() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "spbp5_repeat_mill_blade",
        "choices": ["yes", "no"],
        "repeat": 0,
        "max_repeats": 5,
        "blade_per": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T143", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "mill accepted: {out}");
}

/// spbp5_wr_pay_add_hand confirm: yes (creator gates affordability;
/// generic agrees — pinned).
#[test]
fn spbp5_wr_pay_confirm_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_wr_pay_add_hand",
        "step": "confirm",
        "choices": ["yes", "no"],
        "ability": {"type": "auto_main_wr_pay_energy_add_hand", "cost": 1},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T144", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "pay accepted: {out}");
}

/// spbp5_wr_pay_add_hand pick step: strongest candidate {card_id}.
#[test]
fn spbp5_wr_pay_pick_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_wr_pay_add_hand",
        "step": "pick",
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T145", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest just-moved: {out}");
}

/// spbp5_pick_wr_live: strongest candidate Live {card_id} (pinned).
#[test]
fn spbp5_pick_wr_live_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_pick_wr_live",
        "candidates": [
            card("weaklv", "PL!SP-sd1-038-L", json!({"card_type_en": "Live", "score": 3})),
            card("stronglv", "PL!SP-sd1-039-L", json!({"card_type_en": "Live", "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T146", "p1", state));
    assert_eq!(out["data"]["card_id"], "stronglv", "strongest WR live: {out}");
}

/// spbp5_wait_discard_surveil discard step: exact cheapest (pinned).
#[test]
fn spbp5_wait_discard_surveil_discards_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!SP-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "spbp5_wait_discard_surveil",
        "step": "discard",
        "ability": {"type": "optional_wait_self_discard_look_reveal_group", "discard": 1, "look": 5, "min_cost": 9},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T147", "p1", state));
    assert_eq!(
        out["data"]["discard_ids"],
        json!(["hweak"]),
        "cheapest discarded: {out}"
    );
}

/// pick_live_match_success_heart: bonus hearts only when the picked
/// Live's name matches a Success Live — prefer the matching
/// candidate over the strongest overall.
#[test]
fn pick_live_match_prefers_name_match_over_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["success_lives"] = json!([
        card("succ1", "PL!SP-sd1-038-L", json!({"card_type_en": "Live", "name_en": "Song B"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "pick_live_match_success_heart",
        "candidates": [
            card("stronglive", "PL!SP-sd1-039-L", json!({"card_type_en": "Live", "score": 9, "name_en": "Song A"})),
            card("matchlive", "PL!SP-sd1-038-L", json!({"card_type_en": "Live", "score": 3, "name_en": "Song B"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T148", "p1", state));
    assert_eq!(
        out["data"]["card_id"], "matchlive",
        "name-matching live picked for bonus hearts: {out}"
    );
}

/// spbp5_wait_discard_surveil confirm: yes (pinned).
#[test]
fn spbp5_wait_discard_surveil_confirm_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "spbp5_wait_discard_surveil",
        "step": "confirm",
        "choices": ["yes", "no"],
        "ability": {"type": "optional_wait_self_discard_look_reveal_group", "discard": 1},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T149", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm accepted: {out}");
}

/// pick_named_members_grant_hearts pick_named step: only NAMED
/// candidates are legal (handler throws otherwise) — weakest named
/// beats strongest non-named by {slot}.
#[test]
fn pick_named_hearts_prefers_named_candidate() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_named_members_grant_hearts",
        "step": "pick_named",
        "named_list": ["Kanon Shibuya"],
        "candidates": [
            card("nonnamed", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "left", "named": false, "name_en": "Ren Hazura"})),
            card("namedweak", "PL!SP-sd1-001-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "right", "named": true, "name_en": "Kanon Shibuya"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T150", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "named candidate slot: {out}");
}

/// pick_named_members_grant_hearts pick_other step: strongest
/// candidate slot (pinned).
#[test]
fn pick_named_hearts_other_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_named_members_grant_hearts",
        "step": "pick_other",
        "first_slot": "center",
        "candidates": [
            card("weak", "PL!SP-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!SP-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T151", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest other slot: {out}");
}

/// pick_other_heart_member_bonus: strongest candidate {slot} (pinned).
#[test]
fn pick_other_heart_bonus_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_other_heart_member_bonus",
        "hearts": [{"color": "pink", "count": 1}],
        "candidates": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T152", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest bonus slot: {out}");
}

/// pick_number_reveal_deck_top pick_number step: {number} =
/// median cost of our main deck (sd1-001 x60 in req fixture =
/// DB cost 13). Generic has no choices/candidates -> unmapped.
#[test]
fn pick_number_reveal_chooses_median_cost() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_number_reveal_deck_top",
        "step": "pick_number",
        "numbers": (0..=30).collect::<Vec<i64>>(),
        "min_number": 0,
        "max_number": 99,
        "ability": {"type": "pick_number_reveal_deck_top", "blade_amount": 2},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T153", "p1", state));
    assert_eq!(out["data"]["number"], 13, "median deck cost: {out}");
}

/// pick_number_reveal_deck_top resolve_reveal step: confirm.
#[test]
fn pick_number_reveal_confirm_applies() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_number_reveal_deck_top",
        "step": "resolve_reveal",
        "chosen_number": 4,
        "revealed": card("top1", "PL!HS-sd1-001-SD", json!({})),
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T154", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm applies effect: {out}");
}

/// pick_group_member_blade_faceup: strongest candidate slot (pinned).
#[test]
fn pick_group_blade_faceup_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pick_group_member_blade_faceup",
        "group": "Nijigasaki",
        "candidates": [
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!N-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T155", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest group slot: {out}");
}

/// pick_surveil_heart_threshold: handler reads {choice:"<instance_id>"}
/// (generic sends {card_id} -> treated as skip, effect wasted).
#[test]
fn pick_surveil_heart_threshold_sends_choice_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_surveil_heart_threshold",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T153", "p1", state));
    assert_eq!(out["data"]["choice"], "strong", "choice carries instance id: {out}");
}

/// pick_other_blade_member_bonus: strongest candidate {slot} (pinned).
#[test]
fn pick_other_blade_bonus_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_other_blade_member_bonus",
        "blade": 1,
        "candidates": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T154", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "strongest bonus slot: {out}");
}

/// surveil_pick_one_hand_rest_top: strongest looked card {card_id}
/// to hand, rest back to deck top (generic agrees; pinned).
#[test]
fn surveil_pick_one_rest_top_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "surveil_pick_one_hand_rest_top",
        "candidates": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "look_cards": [
            card("weak", "PL!HS-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!HS-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T155", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest looked card: {out}");
}

/// surveil_pick_one_hand_rest_wr: strongest looked card {card_id}
/// to hand, rest to WR (pinned).
#[test]
fn surveil_pick_one_rest_wr_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "surveil_pick_one_hand_rest_wr",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "look_cards": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T156", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest looked card: {out}");
}

/// pick_same_name_member: handler reads {member_id} only
/// (generic {card_id} throws 'Choose a Member').
#[test]
fn pick_same_name_member_sends_member_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_same_name_member",
        "candidates": [
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!N-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T157", "p1", state));
    assert_eq!(out["data"]["member_id"], "strong", "member_id payload: {out}");
}

/// pick_wr_members_deck_top: exact pick_count strongest as
/// {card_ids} (pinned; generic agrees).
#[test]
fn pick_wr_members_deck_top_sends_card_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_wr_members_deck_top",
        "pick_count": 2,
        "candidates": [
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("mid", "PL!N-sd1-003-SD", json!({"blade": 3})),
            card("strong", "PL!N-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T158", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["strong", "mid"]),
        "top two to deck top: {out}"
    );
}

/// play_stacked_member_from_under: combined confirm+pick — yes must
/// carry {card_id, slot} (generic yes sends neither -> throw).
#[test]
fn play_stacked_from_under_sends_card_and_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src0", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "play_stacked_member_from_under",
        "source_id": "src0",
        "source_slot": "center",
        "empty_slots": ["left", "right"],
        "choices": ["yes", "no"],
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T159", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "play accepted: {out}");
    assert_eq!(out["data"]["card_id"], "strong", "strongest stacked played: {out}");
    assert_eq!(out["data"]["slot"], "left", "first empty slot: {out}");
}

/// pl_muse_stack_heart_choice: deficit color (pinned; generic
/// heart-words branch agrees).
#[test]
fn pl_muse_stack_heart_choice_deficit() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!-sd1-026-SD", json!({
            "card_type_en": "Live",
            "required_hearts": [{"color": "blue", "count": 2}],
        })),
    ]);
    state["pending_prompt"] = json!({
        "type": "pl_muse_stack_heart_choice",
        "heart_choices": ["pink", "yellow", "blue"],
        "choices": ["pink", "yellow", "blue"],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T160", "p1", state));
    assert_eq!(out["data"]["choice"], "blue", "deficit color: {out}");
}

/// replace_success_with_wr_live confirm: swap only when a WR Live
/// outscores the source Live (generic always-yes swaps down).
#[test]
fn replace_success_confirm_declines_without_gain() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("srcL", "PL!-sd1-026-SD", json!({"card_type_en": "Live", "score": 9})),
    ]);
    state["players"]["p1"]["waiting_room"] = json!([
        card("wrlive", "PL!-sd1-021-SD", json!({"card_type_en": "Live", "score": 3, "group": "μ's"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "replace_success_with_wr_live",
        "step": "confirm",
        "source_id": "srcL",
        "choices": ["yes", "no"],
        "ability": {"type": "replace_success_with_wr_live", "group": "μ's"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T162", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "downhill swap declined: {out}");
}

/// replace_success_with_wr_live confirm gain case: accept.
#[test]
fn replace_success_confirm_accepts_on_gain() {
    let mut cache = cache();
    let mut state = base_state("live_success_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("srcL", "PL!-sd1-026-SD", json!({"card_type_en": "Live", "score": 3})),
    ]);
    state["players"]["p1"]["waiting_room"] = json!([
        card("wrlive", "PL!-sd1-021-SD", json!({"card_type_en": "Live", "score": 9, "group": "μ's"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "replace_success_with_wr_live",
        "step": "confirm",
        "source_id": "srcL",
        "choices": ["yes", "no"],
        "ability": {"type": "replace_success_with_wr_live", "group": "μ's"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T161", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "uphill swap accepted: {out}");
}

/// pl_muse_wr_pick_sequence: strongest candidate {card_id} (pinned).
#[test]
fn pl_muse_wr_pick_sequence_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pl_muse_wr_pick_sequence",
        "step": "pick_member",
        "step_index": 0,
        "allow_skip": true,
        "candidates": [
            card("weak", "PL!-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("strong", "PL!-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T163", "p1", state));
    assert_eq!(out["data"]["card_id"], "strong", "strongest WR pick: {out}");
}

/// pick_wr_distinct_lives_opp_choice: offer the two WEAKEST
/// distinct-named WR Lives (opponent then picks one for our hand;
/// strong lives stay in WR). Generic top-2 strongest can also be
/// same-name pair -> handler throws.
#[test]
fn pick_wr_distinct_lives_offers_weakest_distinct() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_wr_distinct_lives_opp_choice",
        "pick_count": 2,
        "candidates": [
            card("strongA", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 9, "name_en": "Song A"})),
            card("strongA2", "PL!S-sd1-040-L", json!({"card_type_en": "Live", "score": 8, "name_en": "Song A"})),
            card("weakB", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 3, "name_en": "Song B"})),
            card("weakC", "PL!S-sd1-037-L", json!({"card_type_en": "Live", "score": 1, "name_en": "Song C"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T164", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["weakC", "weakB"]),
        "weakest distinct lives offered: {out}"
    );
}

/// opp_pick_wr_live_offer: as the picker, give opponent the
/// WEAKEST offered live ({choice:"<id>"}; generic first-choice
/// gives the strongest).
#[test]
fn opp_pick_wr_live_offer_gives_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "opp_pick_wr_live_offer",
        "choices": ["stronglv", "weaklv"],
        "candidates": [
            card("stronglv", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 9})),
            card("weaklv", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 3})),
        ],
        "responder": "p2",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T165", "p2", state));
    assert_eq!(out["data"]["choice"], "weaklv", "weakest given away: {out}");
}

/// pick_wr_live_deck_top: strongest candidate {card_id} (pinned).
#[test]
fn pick_wr_live_deck_top_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_wr_live_deck_top",
        "candidates": [
            card("weaklv", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 3})),
            card("stronglv", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T166", "p1", state));
    assert_eq!(out["data"]["card_id"], "stronglv", "strongest live to top: {out}");
}

/// pick_baton_entered_member_heart: handler reads {slot} only and
/// validates it against candidate slots. Strongest gets the heart;
/// after a rejection the next candidate's slot is used.
#[test]
fn baton_entered_heart_strongest_slot_and_rotation() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"}));
    state["players"]["p1"]["stage"]["right"] =
        card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"}));
    state["pending_prompt"] = json!({
        "type": "pick_baton_entered_member_heart",
        "color": "red",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!S-sd1-002-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T167", "p1", state.clone()));
    assert_eq!(out["data"]["slot"], "right", "strongest baton-entered slot: {out}");

    let mut req2 = req("T167", "p1", state);
    req2.feedback = Some(json!({
        "failed_type": "resolve_prompt",
        "failed_card_id": "strong",
        "failed_data_keys": ["slot"],
    }));
    let out2 = pick_action(&mut cache, &req2);
    assert_eq!(out2["data"]["slot"], "left", "rotation to next slot: {out2}");
}

/// play_wr_members_combined_cost: select the best subset within
/// max_count/max_combined_cost/empty slots. The dict-strongest
/// single card costs 5 > budget 4, so the legal optimum is the
/// two cost-2 members (combined exactly 4).
#[test]
fn combined_cost_plays_best_legal_pair() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "play_wr_members_combined_cost",
        "max_count": 2,
        "max_combined_cost": 4,
        "slots": ["left", "center"],
        "candidates": [
            card("big", "PL!S-sd1-001-SD", json!({"cost": 5, "blade": 9, "score": 9})),
            card("midweak", "PL!S-sd1-003-SD", json!({"cost": 2, "blade": 4, "score": 4})),
            card("midstrong", "PL!S-sd1-002-SD", json!({"cost": 2, "blade": 5, "score": 5})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T168", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["midstrong", "midweak"]),
        "best legal pair within combined cost: {out}"
    );
}

/// play_wr_members_combined_cost with every candidate over budget:
/// skip cleanly instead of sending an illegal pick.
#[test]
fn combined_cost_skips_when_all_over_budget() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "play_wr_members_combined_cost",
        "max_count": 2,
        "max_combined_cost": 4,
        "slots": ["left", "center"],
        "candidates": [
            card("big1", "PL!S-sd1-001-SD", json!({"cost": 5, "blade": 9, "score": 9})),
            card("big2", "PL!S-sd1-002-SD", json!({"cost": 6, "blade": 8, "score": 8})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T169", "p1", state));
    assert_eq!(out["data"]["choice"], "skip", "no legal subset: {out}");
    assert!(out["data"].get("card_ids").is_none(), "no illegal ids: {out}");
}

/// play_wr_members_combined_cost respects the empty-slot cap even
/// when max_count and budget would allow more.
#[test]
fn combined_cost_respects_empty_slot_cap() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "play_wr_members_combined_cost",
        "max_count": 3,
        "max_combined_cost": 10,
        "slots": ["left"],
        "candidates": [
            card("cheapweak", "PL!S-sd1-006-SD", json!({"cost": 1, "blade": 1, "score": 1})),
            card("cheapmid", "PL!S-sd1-003-SD", json!({"cost": 1, "blade": 4, "score": 4})),
            card("cheapstrong", "PL!S-sd1-002-SD", json!({"cost": 1, "blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T170", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["cheapstrong"]),
        "only one empty slot: {out}"
    );
}

/// Tier-2 fidelity: PHP member `entered_turn == turn` translates
/// into Rust `deployed_this_turn` (the entered-this-turn analogue).
#[test]
fn tier2_entered_turn_marks_deployed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"entered_turn": 1}));
    state["players"]["p1"]["stage"]["right"] =
        card("m2", "PL!N-sd1-002-SD", json!({}));
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T171", "p1", state));
    assert_eq!(
        out["before"]["p1"]["deployed"],
        json!(["PL!N-sd1-001-SD"]),
        "entered_turn this turn only: {out}"
    );
}

/// Tier-2 fidelity: a baton-entered member this turn (PHP
/// `entered_via_baton` + `entered_turn`) lands in
/// `deployed_this_turn` — Rust has no separate baton-entered field,
/// so this list is the faithful analogue (named divergence class:
/// clone sims cannot distinguish baton-entered from played).
#[test]
fn tier2_baton_entered_member_in_deployed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card(
        "m1",
        "PL!N-sd1-001-SD",
        json!({"entered_turn": 1, "entered_via_baton": true, "entered_this_turn": true}),
    );
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T172", "p1", state));
    assert_eq!(
        out["before"]["p1"]["deployed"],
        json!(["PL!N-sd1-001-SD"]),
        "baton-entered this turn is deployed: {out}"
    );
}

/// Tier-2 fidelity: PHP member `active=false` (rested) translates
/// to waited orientation even when `in_wait` is absent.
#[test]
fn tier2_active_false_member_is_waited() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"active": false}));
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T173", "p1", state));
    assert_eq!(
        out["before"]["p1"]["waited_slots"],
        json!([1]),
        "active=false member waited: {out}"
    );
}

/// Tier-2 fidelity: `abilities_used` keys — plain `"<inst>:<idx>"`
/// and inherit tails `"<host>:inherit:<stacked>:<srcIdx>"` — both
/// increment the clone's turn-limited counter for the trailing index.
#[test]
fn tier2_abilities_used_plain_and_inherit_counted() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card(
        "m1",
        "PL!N-sd1-001-SD",
        json!({"abilities_used": {"m1:0": true, "m1:inherit:stk:2": true}}),
    );
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T174", "p1", state));
    let uses = &out["before"]["p1"]["ability_uses"];
    assert_eq!(uses["PL!N-sd1-001-SD#0"], 1, "plain key counted: {out}");
    assert_eq!(uses["PL!N-sd1-001-SD#2"], 1, "inherit tail counted: {out}");
}

/// Tier-2 fidelity: `_auto_uses_<idx>` counters translate into the
/// clone's turn-limited counter at the right index.
#[test]
fn tier2_auto_uses_counted() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"_auto_uses_1": 2}));
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T175", "p1", state));
    assert_eq!(
        out["before"]["p1"]["ability_uses"]["PL!N-sd1-001-SD#1"], 2,
        "_auto_uses_1 counted: {out}"
    );
}

/// Tier-2 fidelity: stage member `live_blade_bonus` translates
/// into the clone blade modifier total.
#[test]
fn tier2_live_blade_bonus_translated() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"live_blade_bonus": 3}));
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T176", "p1", state));
    assert_eq!(out["before"]["p1"]["blade_mods"], 3, "blade bonus: {out}");
}

/// Tier-2 fidelity: `bonus_hearts` entries (object {color,count}
/// and bare strings) translate via the color-name map.
#[test]
fn tier2_bonus_hearts_colors_translated() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card(
        "m1",
        "PL!N-sd1-001-SD",
        json!({"bonus_hearts": [{"color": "blue", "count": 2}, "red"]}),
    );
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T177", "p1", state));
    assert_eq!(
        out["before"]["p1"]["mod_hearts"],
        json!({"Heart05": 2, "Heart02": 1}),
        "bonus heart colors: {out}"
    );
}

/// Tier-4 genuine trigger order for live_start_order_sources:
/// clone live-start scan enqueues Live + Member sources; bot orders
/// them via native SelectAutoAbility picks. Prompt candidates are
/// member-first; genuine order must differ (bot-chosen), while the
/// old adapter returned prompt order verbatim.
#[test]
fn order_sources_genuine_bot_order() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["live_zone"] = json!([
        card("lv1", "PL!N-sd2-026-SD2", json!({"card_type_en": "Live"})),
    ]);
    state["players"]["p1"]["stage"]["center"] =
        card("pr036", "PL!N-PR-036-PR", json!({}));
    state["players"]["p1"]["stage"]["right"] =
        card("other", "PL!N-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "live_start_order_sources",
        "candidates": [
            card("pr036", "PL!N-PR-036-PR", json!({})),
            card("lv1", "PL!N-sd2-026-SD2", json!({"card_type_en": "Live"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T178", "p1", state));
    assert_eq!(
        out["data"]["card_ids"],
        json!(["lv1", "pr036"]),
        "bot-chosen trigger order: {out}"
    );
}

/// Tier-2 fidelity: PHP `entered_this_turn=true` alone (no
/// `entered_turn` stamp) also marks the member deployed this turn.
/// Probe note: no parsed Rust condition reads a persistent
/// `entered_via_baton` field (all baton hits are movement-watch
/// `baton_touch_trigger`s evaluated during resolution), so the
/// deployed list is the only state the clone needs here.
#[test]
fn tier2_entered_this_turn_flag_marks_deployed() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"entered_this_turn": true}));
    let out = rabuka_engine::game::llcg::outcome_summary(&mut cache, &req("T179", "p1", state));
    assert_eq!(
        out["before"]["p1"]["deployed"],
        json!(["PL!N-sd1-001-SD"]),
        "entered_this_turn flag deployed: {out}"
    );
}

/// sbp6_hand_deck_position: handler needs {discard_ids:[1]} +
/// position; generic sends bare {choice:"bottom"} -> throw loop.
#[test]
fn sbp6_hand_deck_position_sends_discard_and_bottom() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["players"]["p1"]["hand"] = json!([
        card("hstrong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("hweak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp6_hand_deck_position",
        "choices": ["top", "bottom"],
        "count": 1,
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T180", "p1", state));
    assert_eq!(out["data"]["discard_ids"], json!(["hweak"]), "weakest buried: {out}");
    assert_eq!(out["data"]["choice"], "bottom", "deck bottom: {out}");
}

/// opp_pick_hidden_hand: prompt carries only hand_slots ids (no
/// candidates/choices) — generic returns unmapped Err.
#[test]
fn opp_pick_hidden_hand_sends_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("a", "PL!S-sd1-001-SD", json!({})),
        card("b", "PL!S-sd1-002-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "opp_pick_hidden_hand",
        "owner": "p1",
        "responder": "p1",
        "hand_slots": [{"instance_id": "a"}, {"instance_id": "b"}],
    });
    let out = pick_action(&mut cache, &req("T181", "p1", state));
    assert_eq!(out["data"]["card_id"], "a", "first hidden slot id: {out}");
}

/// optional_wait_group_member_draw_discard pick_member step:
/// singular {member_id} (weakest group member); confirm accepts
/// whenever a stage member exists (generic hand>3 rule declines).
#[test]
fn wait_group_draw_discard_pick_member_sends_member_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_wait_group_member_draw_discard",
        "step": "pick_member",
        "group": "Nijigasaki",
        "stage_members": [
            card("strong", "PL!N-sd1-012-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
            card("weak", "PL!N-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T182", "p1", state));
    assert_eq!(out["data"]["member_id"], "weak", "weakest member waited: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["stage"]["center"] =
        card("m1", "PL!N-sd1-001-SD", json!({"group": "Nijigasaki"}));
    state2["pending_prompt"] = json!({
        "type": "optional_wait_group_member_draw_discard",
        "choices": ["yes", "no"],
        "ability": {"type": "optional_wait_group_member_draw_discard", "group": "Nijigasaki"},
        "responder": "p1",
        "owner": "p1",
    });
    let out2 = pick_action(&mut cache, &req("T182", "p1", state2));
    assert_eq!(out2["data"]["choice"], "yes", "confirm accepts with member present: {out2}");
}

/// stack_energy_zone_pick need==1: always {card_ids} (generic
/// single-pick sends {card_id} -> handler throws).
#[test]
fn stack_energy_pick_one_sends_card_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "stack_energy_zone_pick",
        "energy_count": 1,
        "max_pick": 1,
        "source_slot": "center",
        "candidates": [energy("e1", true), energy("e2", true)],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T183", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["e1"]), "card_ids even at need=1: {out}");
}

/// stack_wr_under: handler reads {instance_ids} only (generic
/// card_ids silently stacks 0).
#[test]
fn stack_wr_under_sends_instance_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("w1", "PL!-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        card("w2", "PL!-sd1-003-SD", json!({"blade": 3})),
        card("w3", "PL!-sd1-002-SD", json!({"blade": 9, "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "stack_wr_under",
        "count": 2,
        "candidates": [
            card("w1", "PL!-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("w2", "PL!-sd1-003-SD", json!({"blade": 3})),
            card("w3", "PL!-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T184", "p1", state));
    assert_eq!(out["data"]["instance_ids"], json!(["w3", "w2"]), "strongest stacked: {out}");
}

/// pb2_pick_unstack_toggle unstack step: {instance_ids} (generic
/// card_id -> nothing unstacked, toggle step never opens).
#[test]
fn pb2_unstack_toggle_sends_instance_ids() {
    let mut cache = cache();
    let mut state = base_state("live_start_effects");
    state["pending_prompt"] = json!({
        "type": "pb2_pick_unstack_toggle",
        "step": "unstack",
        "max": 3,
        "candidates": [
            card("s1", "PL!-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
            card("s2", "PL!-sd1-002-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T185", "p1", state));
    assert_eq!(out["data"]["instance_ids"], json!(["s2"]), "strongest unstacked: {out}");
}

/// reveal_hand_member_cost_live_score: {card_ids} subset summing to
/// a milestone (generic single card_id -> total 0, no bonus).
#[test]
fn reveal_hand_cost_sends_milestone_subset() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("m4", "PL!S-sd1-004-SD", json!({"cost": 4})),
        card("m6", "PL!S-sd1-006-SD", json!({"cost": 6})),
    ]);
    state["pending_prompt"] = json!({
        "type": "reveal_hand_member_cost_live_score",
        "milestones": [10, 20, 30],
        "candidates": [
            card("m4", "PL!S-sd1-004-SD", json!({"cost": 4})),
            card("m6", "PL!S-sd1-006-SD", json!({"cost": 6})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T186", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["m4", "m6"]), "milestone subset revealed: {out}");
}

/// sbp5_wr_lives_deck_top: iterative singular {card_id} (generic
/// card_ids -> handler finishes immediately, nothing deck-topped).
#[test]
fn sbp5_wr_lives_deck_top_sends_single_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp5_wr_lives_deck_top",
        "max_pick": 4,
        "picked": [],
        "candidates": [
            card("l1", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 3})),
            card("l2", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 9})),
            card("l3", "PL!S-sd1-040-L", json!({"card_type_en": "Live", "score": 5})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T187", "p1", state));
    assert_eq!(out["data"]["card_id"], "l2", "strongest live singular: {out}");
}

/// pick_member_blade_bonus: handler requires exactly pick_count
/// {slots} ∈ candidate slots (effects.php:3820-3844); generic sent
/// card ids -> throw loop. Strongest members get the bonus.
#[test]
fn pick_member_blade_bonus_sends_strongest_slots() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_member_blade_bonus",
        "pick_count": 2,
        "blade_amount": 1,
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0, "slot": "left"})),
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9, "slot": "right"})),
            card("mid", "PL!S-sd1-002-SD", json!({"blade": 5, "score": 5, "slot": "center"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T188", "p1", state));
    assert_eq!(out["data"]["slots"], json!(["right", "center"]), "strongest slots: {out}");
}

/// pick_looked_deck_hand with EMPTY eligible_ids: PHP marks the prompt
/// optional and only accepts skip/confirm (effects.php:2290); picking
/// any looked card throws "Card not eligible to pick" (live-attributed
/// dominant resolve_prompt error). Bridge must send skip.
#[test]
fn pick_looked_empty_eligible_sends_skip() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_looked_deck_hand",
        "pick_count": 1,
        "optional": true,
        "eligible_ids": [],
        "candidates": [
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T189", "p1", state));
    assert_eq!(out["data"]["choice"], "skip", "empty eligible -> skip: {out}");
}

/// pick_looked_deck_hand eligible subset: only eligible_ids may be
/// picked even when a stronger ineligible looked card exists.
#[test]
fn pick_looked_eligible_subset_restricts_pool() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pick_looked_deck_hand",
        "pick_count": 1,
        "optional": false,
        "eligible_ids": ["weak"],
        "candidates": [
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": [], "score": 0})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T190", "p1", state));
    assert_eq!(out["data"]["card_id"], "weak", "only eligible picked: {out}");
}

/// reveal_hand_named_stack_under (μ's variant): yes/no confirm whose
/// handler also reads {card_id}; generic bare yes threw forever.
#[test]
fn reveal_named_stack_under_sends_yes_with_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "reveal_hand_named_stack_under",
        "choices": ["yes", "no"],
        "source_slot": "center",
        "ability": {"group": "μ's", "filter": "member", "max_cost": 2},
        "candidates": [
            card("hweak", "PL!S-sd1-006-SD", json!({"cost": 1, "blade": 0, "score": 0})),
            card("hstrong", "PL!S-sd1-002-SD", json!({"cost": 2, "blade": 5, "score": 5})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T191", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm yes: {out}");
    assert_eq!(out["data"]["card_id"], "hstrong", "strongest eligible stacked: {out}");
}

/// discard_member_add_lower_wr_member: exactly 1 Member discard_ids;
/// generic sent bare yes (no count keys on ability) -> throw loop.
/// Cheapest Member (not the cheap Live) must be discarded.
#[test]
fn discard_member_add_lower_sends_member_discard() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("cheap_live", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 1})),
        card("member9", "PL!S-sd1-012-SD", json!({"card_type_en": "Member", "blade": 9, "score": 9, "cost": 3})),
        card("member5", "PL!S-sd1-002-SD", json!({"card_type_en": "Member", "blade": 3, "score": 3, "cost": 5})),
        card("filler", "PL!S-sd1-003-SD", json!({"card_type_en": "Member", "blade": 4, "cost": 2})),
    ]);
    state["pending_prompt"] = json!({
        "type": "discard_member_add_lower_wr_member",
        "choices": ["yes", "no"],
        "ability": {"once_per_turn": true},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T192", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm yes: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["member5"]), "highest-cost member discarded: {out}");
}

/// wait_subunit_member_pick: shared wait branch sends {member_ids}
/// (handler reads only that key) — regression pin for the verified-safe path.
#[test]
fn wait_subunit_pick_sends_member_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "wait_subunit_member_pick",
        "subunit": "BiBi",
        "max_members": 1,
        "stage_members": [
            card("m1", "PL!S-sd1-001-SD", json!({"slot": "left"})),
            card("m2", "PL!S-sd1-002-SD", json!({"slot": "center"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T193", "p1", state));
    assert_eq!(out["data"]["member_ids"], json!(["m1"]), "member_ids key: {out}");
}

/// optional_discard_subunit_draw_buff_cost: discard must match the
/// prompt subunit; generic cheapest-any-hand threw. No match -> no.
#[test]
fn subunit_discard_sends_matching_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("cheap_other", "PL!S-sd1-006-SD", json!({"group": "μ's", "blade": 0, "score": 0})),
        card("doll_exp", "PL!S-sd1-012-SD", json!({"subunit": "DOLLCHESTRA", "blade": 9, "score": 9})),
        card("doll_cheap", "PL!S-sd1-002-SD", json!({"subunit": "DOLLCHESTRA", "blade": 2, "score": 2})),
        card("filler", "PL!S-sd1-003-SD", json!({"group": "Aqours", "blade": 4})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_subunit_draw_buff_cost",
        "subunit": "DOLLCHESTRA",
        "choices": ["yes", "no"],
        "ability": {"discard": 1, "discard_subunit": "DOLLCHESTRA"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T194", "p1", state));
    assert_eq!(out["data"]["discard_ids"], json!(["doll_cheap"]), "cheapest subunit discarded: {out}");
}

/// pb2_pick_distinct_discard_wait_opp discard step: distinct card
/// names required; cheapest-N duplicates the name -> handler throw.
#[test]
fn pb2_distinct_discard_dedupes_names() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pb2_pick_distinct_discard_wait_opp",
        "step": "discard",
        "count": 2,
        "candidates": [
            card("a1", "PL!S-sd1-001-SD", json!({"name_en": "Alpha", "blade": 0, "score": 0})),
            card("a2", "PL!S-sd1-002-SD", json!({"name_en": "Alpha", "blade": 1, "score": 1})),
            card("b1", "PL!S-sd1-003-SD", json!({"name_en": "Beta", "blade": 5, "score": 5})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T195", "p1", state));
    assert_eq!(out["data"]["discard_ids"], json!(["a1", "b1"]), "distinct names: {out}");
}

/// optional_stage_reposition pick_dest: dest must differ from
/// from_slot; generic re-sent the from-slot -> throw.
#[test]
fn reposition_pick_dest_avoids_from_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("mover", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9}));
    state["pending_prompt"] = json!({
        "type": "optional_stage_reposition",
        "step": "pick_dest",
        "from_slot": "center",
        "target_slots": ["left", "right"],
        "candidates": [
            card("mover", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9, "slot": "center"})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T196", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "empty non-from slot: {out}");
}

/// optional_pay_play_hand_member: handler reads {card_id}; bare yes
/// silently skipped the play. Strongest affordable candidate plays.
#[test]
fn pay_play_hand_member_sends_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_play_hand_member",
        "choices": ["yes", "no"],
        "ability": {"cost": 1},
        "candidates": [
            card("h1", "PL!S-sd1-002-SD", json!({"cost": 1, "blade": 5, "score": 5})),
            card("h2", "PL!S-sd1-006-SD", json!({"cost": 9, "blade": 9, "score": 9})),
        ],
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T197", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm yes: {out}");
    assert_eq!(out["data"]["card_id"], "h1", "affordable candidate played: {out}");
}

/// optional_negate_member_live_start_add_wr: candidates are wrappers;
/// handler matches {choice} to stage ids — generic sent skip (fizzle).
#[test]
fn negate_member_picks_stage_instance_choice() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_negate_member_live_start_add_wr",
        "choices": ["skip", "inst-A"],
        "candidates": [
            {"slot": "center", "summary": {"instance_id": "inst-A", "card_no": "PL!S-sd1-001-SD"}}
        ],
        "ability": {"group": "Superstar"},
        "responder": "p1",
        "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T198", "p1", state));
    assert_eq!(out["data"]["choice"], "inst-A", "non-skip instance choice: {out}");
}

/// pb2_printemps_wait_members: handler demands exactly pick_count
/// {slots}; generic {card_ids,slot} collapsed to 1 -> throw loop.
#[test]
fn pb2_printemps_wait_sends_exact_slots() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pb2_printemps_wait_members",
        "pick_count": 2, "min": 2, "max": 2,
        "candidates": [
            card("a", "PL!S-sd1-001-SD", json!({"slot": "left"})),
            card("b", "PL!S-sd1-002-SD", json!({"slot": "center"})),
            card("c", "PL!S-sd1-003-SD", json!({"slot": "right"})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T199", "p1", state));
    assert_eq!(out["data"]["slots"], json!(["left", "center"]), "exact slots: {out}");
}

/// live_success_pay_choice_wr_add confirm: unaffordable yes threw
/// forever (ungated creator); decline when active energy < cost.
#[test]
fn live_success_pay_choice_declines_when_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": false},
    ]);
    state["pending_prompt"] = json!({
        "type": "live_success_pay_choice_wr_add",
        "step": "confirm",
        "choices": ["yes", "no"],
        "ability": {"cost": 1},
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T200", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable -> no: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
    ]);
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T200", "p1", state2));
    assert_eq!(out2["data"]["choice"], "yes", "affordable -> yes: {out2}");
}

/// optional_pay_energy_up_to: handler intval(choice)=paid; generic
/// always sent "0" (silent zero effect).
#[test]
fn pay_energy_up_to_pays_max_affordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_energy_up_to",
        "choices": ["0", "1", "2"],
        "ability": {"max_cost": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T201", "p1", state));
    assert_eq!(out["data"]["choice"], "2", "pays max affordable: {out}");
}

/// optional_discard_blade_per_card: up-to-max_discard cheapest discards;
/// generic never read max_discard -> zero discards.
#[test]
fn discard_blade_per_card_discards_max_cheapest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("exp", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
        card("cheap1", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
        card("cheap2", "PL!S-sd1-002-SD", json!({"blade": 1, "score": 1})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_blade_per_card",
        "choices": ["yes", "no"],
        "max_discard": 2,
        "ability": {"max_discard": 2, "blade_per": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T202", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm yes: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["cheap1", "cheap2"]), "cheapest max discarded: {out}");
}

/// optional_discard_activate_wait_hearts confirm at hand==3: generic
/// hand>3 gate declined a legal exactly-2 discard. Accept iff a
/// waited member exists and hand can pay 2.
#[test]
fn discard_activate_wait_accepts_at_hand_three() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-002-SD", json!({"active": false}));
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({"blade": 1})),
        card("h2", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
        card("h3", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_activate_wait_hearts",
        "choices": ["yes", "no"],
        "ability": {"discard": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T203", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "accept at hand==3: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["h2", "h1"]), "2 cheapest discarded: {out}");
}

/// batch99_stack_wr_member: send {card_id, slot} with a non-source
/// occupied stage target; generic sent no slot (source fallback).
#[test]
fn batch99_stack_sends_non_source_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("host_l", "PL!S-sd1-001-SD", json!({}));
    state["players"]["p1"]["stage"]["center"] =
        card("host_c", "PL!S-sd1-002-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "batch99_stack_wr_member",
        "under_any_stage": true,
        "source_slot": "center",
        "stage_targets": [{"slot": "left"}, {"slot": "center"}, {"slot": "right"}],
        "candidates": [
            card("w", "PL!S-sd1-003-SD", json!({"blade": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T204", "p1", state));
    assert_eq!(out["data"]["card_id"], "w", "wr pick: {out}");
    assert_eq!(out["data"]["slot"], "left", "non-source occupied slot: {out}");
}

/// discard_subunit_hand_draw: any-number discard_ids (draws n+1);
/// generic sent exactly 1. Discard all subunit candidates.
#[test]
fn discard_subunit_hand_draw_discards_all_candidates() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "discard_subunit_hand_draw",
        "subunit": "DOLLCHESTRA",
        "candidates": [
            card("m1", "PL!S-sd1-001-SD", json!({})),
            card("m2", "PL!S-sd1-002-SD", json!({})),
            card("m3", "PL!S-sd1-003-SD", json!({})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T205", "p1", state));
    assert_eq!(out["data"]["discard_ids"], json!(["m1", "m2", "m3"]), "all candidates discarded: {out}");
}

/// pb2_pick_opp_wait_activate pick step: {slots} up to prompt.max;
/// generic ignored `max` and silently activated only 1.
#[test]
fn pb2_opp_wait_activate_sends_all_slots() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pb2_pick_opp_wait_activate",
        "step": "pick",
        "max": 3, "min": 1, "up_to": true,
        "candidates": [
            card("a", "PL!S-sd1-001-SD", json!({"slot": "left"})),
            card("b", "PL!S-sd1-002-SD", json!({"slot": "center"})),
            card("c", "PL!S-sd1-003-SD", json!({"slot": "right"})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T206", "p1", state));
    assert_eq!(out["data"]["slots"], json!(["left", "center", "right"]), "all slots: {out}");
}

/// sbp5_pay_energy_wr_subunit_blade: yes only if affordable AND a
/// subunit-matching card exists in WR (handler throws otherwise).
#[test]
fn sbp5_pay_wr_blade_gates_on_wr_match() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
    ]);
    state["players"]["p1"]["waiting_room"] = json!([
        card("wr_other", "PL!S-sd1-001-SD", json!({"group": "μ's"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp5_pay_energy_wr_subunit_blade",
        "choices": ["yes", "no"],
        "ability": {"cost": 1, "subunit": "Saint Snow"},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T207", "p1", state.clone()));
    assert_eq!(out["data"]["choice"], "no", "no WR match -> no: {out}");

    let mut state2 = state;
    state2["players"]["p1"]["waiting_room"] = json!([
        card("wr_ss", "PL!S-sd1-038-L", json!({"subunit": "Saint Snow"})),
    ]);
    let out2 = pick_action(&mut cache, &req("T207", "p1", state2));
    assert_eq!(out2["data"]["choice"], "yes", "WR match -> yes: {out2}");
}

/// optional_discard_add_cb_member_hs_live confirm: exact
/// prompt.discard discards; generic hand>3 gate declined at hand<=3.
#[test]
fn discard_add_cb_accepts_exact_discard() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({"blade": 1})),
        card("h2", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_add_cb_member_hs_live",
        "choices": ["yes", "no"],
        "discard": 2,
        "ability": {"discard": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T208", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "accept at hand==2: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["h2", "h1"]), "exact discards: {out}");
}

/// sbp5_discard_bladeless_wr_live discard step: only Members with
/// empty blade_hearts, up to max_discard (s_bp5_effects.php:671).
#[test]
fn sbp5_bladeless_discard_filters_blade_hearts() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("bladed", "PL!S-sd1-012-SD", json!({"blade_hearts": [{"color": "pink", "count": 1}], "blade": 9})),
        card("free1", "PL!S-sd1-006-SD", json!({"blade_hearts": [], "blade": 0, "score": 0})),
        card("free2", "PL!S-sd1-002-SD", json!({"blade_hearts": [], "blade": 1, "score": 1})),
        card("free3", "PL!S-sd1-003-SD", json!({"blade_hearts": [], "blade": 5, "score": 5})),
    ]);
    state["pending_prompt"] = json!({
        "type": "sbp5_discard_bladeless_wr_live",
        "step": "discard",
        "max_discard": 2,
        "ability": {"max_discard": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T209", "p1", state));
    assert_eq!(out["data"]["discard_ids"], json!(["free1", "free2"]), "bladeless only, capped: {out}");
}

/// opponent_text_answer: no candidates/choices — generic returned
/// unmapped Err forever. Answer text must classify to a choice key.
#[test]
fn opponent_text_answer_sends_classifying_text() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "opponent_text_answer",
        "ability": {
            "prompt": "What do you like?",
            "choices": {
                "you": {"effect": {"type": "both_draw"}},
                "choco_mint": {"effect": {"type": "both_discard_hand"}},
                "other": {"effect": {"type": "both_stages_blade_bonus", "amount": 1}}
            }
        },
        "responder": "p1", "owner": "p2",
    });
    let out = pick_action(&mut cache, &req("T210", "p1", state));
    assert_eq!(out["data"]["answer_text"], "you", "classifies to you: {out}");
}

/// opp_blind_pick_hand_reveal: exactly pick_count {card_ids} from the
/// responder's hand; including a Live denies the opponent draw.
#[test]
fn opp_blind_pick_includes_live_to_deny_draw() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("m9", "PL!S-sd1-012-SD", json!({"card_type_en": "Member", "blade": 9, "score": 9})),
        card("live3", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 3})),
        card("m1", "PL!S-sd1-006-SD", json!({"card_type_en": "Member", "blade": 0, "score": 0, "hearts": []})),
        card("m5", "PL!S-sd1-002-SD", json!({"card_type_en": "Member", "blade": 3, "score": 3})),
    ]);
    state["pending_prompt"] = json!({
        "type": "opp_blind_pick_hand_reveal",
        "pick_count": 3,
        "responder": "p1", "owner": "p2",
    });
    let out = pick_action(&mut cache, &req("T211", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["live3", "m1", "m5"]),
        "weakest live + cheapest others: {out}");
}

/// sbp5_position_change_slot: {target_slot} from prompt.target_slots
/// (energy already paid; generic Err-loop stranded it).
#[test]
fn sbp5_position_change_sends_target_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("occ", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "sbp5_position_change_slot",
        "target_slots": ["left", "right"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T212", "p1", state));
    assert_eq!(out["data"]["target_slot"], "right", "empty target preferred: {out}");
}

/// on_enter_draw_swap_area: handler reads $choice only, must be in
/// prompt.slots; generic Err-loop (slots never collected).
#[test]
fn on_enter_draw_swap_sends_choice_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("occ", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "on_enter_draw_swap_area",
        "slots": ["center", "right"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T213", "p1", state));
    assert_eq!(out["data"]["choice"], "right", "empty slot as choice: {out}");
}

/// score_if_stage_member_hearts: wrapper candidates dropped by
/// collect_candidates (generic Err); pick the slot meeting threshold.
#[test]
fn score_if_hearts_picks_qualifying_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] = card("low", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 2}]}));
    state["players"]["p1"]["stage"]["center"] = card("high", "PL!S-sd1-002-SD",
        json!({"hearts": [{"color": "pink", "count": 7}]}));
    state["pending_prompt"] = json!({
        "type": "score_if_stage_member_hearts",
        "min_hearts": 6, "min_blades": 0, "check_blades": false,
        "candidates": [
            {"slot": "left", "summary": {"instance_id": "low"}},
            {"slot": "center", "summary": {"instance_id": "high"}},
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T214", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "qualifying slot: {out}");
}

/// optional_wait_mus_hearts pick_member + wait_other_group_draw:
/// singular {member_id}; shared wait branch sent {member_ids} -> loop.
#[test]
fn wait_singular_member_id_for_mus_and_other() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_wait_mus_hearts",
        "step": "pick_member",
        "stage_members": [
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "hearts": [{"color": "pink", "count": 3}]})),
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": []})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T215", "p1", state));
    assert_eq!(out["data"]["member_id"], "weak", "mus hearts weakest: {out}");

    let mut state2 = base_state("main_first");
    state2["pending_prompt"] = json!({
        "type": "wait_other_group_draw",
        "step": "pick_member",
        "stage_members": [
            card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "hearts": [{"color": "pink", "count": 3}]})),
            card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "hearts": []})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out2 = pick_action(&mut cache, &req("T215", "p1", state2));
    assert_eq!(out2["data"]["member_id"], "weak", "wait other weakest: {out2}");
}

/// optional_stack_energy_draw: ungated creator; yes throws when the
/// Energy Zone holds fewer than ability.energy cards.
#[test]
fn stack_energy_declines_when_zone_short() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([]);
    state["pending_prompt"] = json!({
        "type": "optional_stack_energy_draw",
        "choices": ["yes", "no"],
        "ability": {"energy": 1},
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T216", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "empty zone -> no: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": false},
    ]);
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T216", "p1", state2));
    assert_eq!(out2["data"]["choice"], "yes", "zone funded -> yes: {out2}");
}

/// auto_subunit_enter_pay_activate_energy: cost at ability.energy_cost;
/// generic pay-gate substring-missed it -> always-yes throw loop.
#[test]
fn auto_subunit_pay_gate_declines_unaffordable() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": false},
    ]);
    state["pending_prompt"] = json!({
        "type": "auto_subunit_enter_pay_activate_energy",
        "choices": ["yes", "no"],
        "ability": {"energy_cost": 1},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T217", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "unaffordable -> no: {out}");
}

/// optional_pos_change_subunit_blade: handler reads {target_slot};
/// generic bare yes threw "Choose target area" forever.
#[test]
fn pos_change_subunit_sends_target_slot_yes() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({}));
    state["pending_prompt"] = json!({
        "type": "optional_pos_change_subunit_blade",
        "choices": ["yes", "no"],
        "target_slots": ["left"],
        "source_slot": "center",
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T218", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "confirm yes: {out}");
    assert_eq!(out["data"]["target_slot"], "left", "target slot sent: {out}");
}

/// bp5_pick_kasumi_stage_hearts: exactly max_members {member_ids};
/// generic {card_ids} threw for max>1 (card_id fallback saved only max=1).
#[test]
fn kasumi_stage_hearts_sends_member_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "bp5_pick_kasumi_stage_hearts",
        "max_members": 2,
        "stage_members": [
            card("a", "PL!S-sd1-001-SD", json!({})),
            card("b", "PL!S-sd1-002-SD", json!({})),
            card("c", "PL!S-sd1-003-SD", json!({})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T219", "p1", state));
    assert_eq!(out["data"]["member_ids"], json!(["a", "b"]), "exact member_ids: {out}");
}

/// pay_energy_reveal_live_wr_superset: reveal the hand Live whose name
/// matches a WR Live (handler pays first, then needs the match).
#[test]
fn pay_reveal_prefers_wr_matching_live() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("wr_match", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "name_en": "Weak Song"})),
    ]);
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "pay_energy_reveal_live_wr_superset",
        "step": "reveal_hand_live",
        "pay_cost": 1,
        "candidates": [
            card("strong_nomatch", "PL!S-sd1-038-L", json!({"name_en": "Strong Song", "score": 9})),
            card("weak_match", "PL!S-sd1-040-L", json!({"name_en": "Weak Song", "score": 1})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T220", "p1", state));
    assert_eq!(out["data"]["card_id"], "weak_match", "matching live revealed: {out}");
}

/// live_start_arise_choice: activate fizzles with no waited own
/// member; wait-mode does real work instead.
#[test]
fn arise_choice_waits_when_no_own_waited() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("arise", "PL!S-sd1-001-SD", json!({"active": true}));
    state["players"]["p2"]["stage"]["left"] =
        card("opp", "PL!S-sd1-002-SD", json!({"active": true}));
    state["pending_prompt"] = json!({
        "type": "live_start_arise_choice",
        "choices": ["activate", "wait"],
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T221", "p1", state));
    assert_eq!(out["data"]["choice"], "wait", "no own waited -> wait: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["stage"]["center"] =
        card("arise", "PL!S-sd1-001-SD", json!({"active": true}));
    state2["players"]["p1"]["stage"]["left"] =
        card("own_waited", "PL!S-sd1-002-SD", json!({"active": false}));
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T221", "p1", state2));
    assert_eq!(out2["data"]["choice"], "activate", "own waited -> activate: {out2}");
}

/// buff_member_matching_discarded_group: {slot} of strongest candidate;
/// "discard" substring hijacked generic into {discard_ids} -> throw.
#[test]
fn buff_matching_discarded_sends_strongest_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "buff_member_matching_discarded_group",
        "candidates": [
            card("weak", "PL!S-sd1-006-SD", json!({"slot": "left", "blade": 0, "score": 0})),
            card("strong", "PL!S-sd1-012-SD", json!({"slot": "center", "blade": 9, "score": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T222", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "strongest slot buffed: {out}");
}

/// bp7 grant_blade_members: {slots} up to dynamic pick_max; generic
/// sent 1 card_id -> Blade to 1 member instead of up to N.
#[test]
fn grant_blade_members_sends_slots_up_to_pick_max() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "bp7_pick_cards",
        "pick_max": 2,
        "ability": {"type": "grant_blade_members"},
        "candidates": [
            card("a", "PL!S-sd1-001-SD", json!({"slot": "left"})),
            card("b", "PL!S-sd1-002-SD", json!({"slot": "center"})),
            card("c", "PL!S-sd1-003-SD", json!({"slot": "right"})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T223", "p1", state));
    assert_eq!(out["data"]["slots"], json!(["left", "center"]), "slots up to pick_max: {out}");
}

/// bp7/bp8 pick_min=pick_max exact counts: prompt_pick_count now reads
/// pick_max/pick_min (generic tail sends the exact count).
#[test]
fn bp7_pick_exact_count_via_pick_max() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "bp7_pick_cards",
        "pick_min": 3, "pick_max": 3,
        "ability": {"type": "trim_hand"},
        "candidates": [
            card("c1", "PL!S-sd1-001-SD", json!({"blade": 0, "score": 0})),
            card("c2", "PL!S-sd1-002-SD", json!({"blade": 1, "score": 1})),
            card("c3", "PL!S-sd1-003-SD", json!({"blade": 2, "score": 2})),
            card("c4", "PL!S-sd1-004-SD", json!({"blade": 9, "score": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T224", "p1", state));
    let ids = out["data"]["card_ids"].as_array().expect("card_ids payload");
    assert_eq!(ids.len(), 3, "exactly 3 picked: {out}");
}

/// optional_discard_blade_draw_if_live: discard a Live to fire the
/// draw; generic cheapest-non-Live lost it (and hand>3 gate declined
/// at hand<=3 — gate now exact-need aware).
#[test]
fn blade_draw_if_live_discards_live() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("cheap_member", "PL!S-sd1-006-SD", json!({"card_type_en": "Member", "blade": 0, "score": 0, "hearts": []})),
        card("live1", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 2})),
        card("strong", "PL!S-sd1-012-SD", json!({"card_type_en": "Member", "blade": 9, "score": 9})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_blade_draw_if_live",
        "choices": ["yes", "no"],
        "ability": {"discard": 1},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T225", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "accept at hand==3: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["live1"]), "live discarded for draw: {out}");
}

/// Yes/no discard gate root fix: exact-need optionals accept at
/// hand==need (was hand>3 silent decline).
#[test]
fn discard_gate_exact_need_accepts_at_hand_equals_need() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({"blade": 1})),
        card("h2", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_discard_look_reveal_subunit",
        "choices": ["yes", "no"],
        "ability": {"discard": 2},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T226", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "hand==need accepts: {out}");
    assert_eq!(out["data"]["discard_ids"], json!(["h2", "h1"]), "exact discards: {out}");
}

/// optional_stack_energy_draw_blade_all: zone-count gate (sibling of
/// tranche-4 stack family that was missed; always-yes was free value).
#[test]
fn stack_blade_all_declines_when_zone_empty() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([]);
    state["pending_prompt"] = json!({
        "type": "optional_stack_energy_draw_blade_all",
        "choices": ["yes", "no"],
        "ability": {"energy": 1},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T227", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "empty zone -> no: {out}");
}

/// sbp5_aqours_blade_or_position: blade silently finishes with no
/// other group member; take position instead (and blade when one exists).
#[test]
fn aqours_blade_or_position_picks_position_without_peer() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"group": "Sunshine"}));
    state["pending_prompt"] = json!({
        "type": "sbp5_aqours_blade_or_position",
        "choices": ["blade", "position"],
        "source_id": "src",
        "ability": {"group": "Sunshine"},
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T228", "p1", state));
    assert_eq!(out["data"]["choice"], "position", "no peer -> position: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"group": "Sunshine"}));
    state2["players"]["p1"]["stage"]["left"] =
        card("peer", "PL!S-sd1-002-SD", json!({"group": "Sunshine"}));
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T228", "p1", state2));
    assert_eq!(out2["data"]["choice"], "blade", "peer exists -> blade: {out2}");
}

/// choice_energy_or_wr_lives_deck_top: energy wasted when every Energy
/// is already active; take the lives branch then.
#[test]
fn energy_or_wr_lives_picks_lives_when_all_active() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "choice_energy_or_wr_lives_deck_top",
        "choices": ["energy", "lives"],
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T229", "p1", state));
    assert_eq!(out["data"]["choice"], "lives", "all active -> lives: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": false},
    ]);
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T229", "p1", state2));
    assert_eq!(out2["data"]["choice"], "energy", "a waited -> energy: {out2}");
}

/// bp7_choose_player: bury opponent's WR members, not your own
/// (generic always sent first choice "self").
#[test]
fn bp7_choose_player_picks_opponent() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "bp7_choose_player",
        "choices": ["self", "opponent"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T230", "p1", state));
    assert_eq!(out["data"]["choice"], "opponent", "opponent chosen: {out}");
}

/// opp_member_match_heart_blade: maximize shared heart color + equal
/// cost + equal blade vs source (generic strongest often matched 0).
#[test]
fn opp_match_heart_blade_maximizes_matches() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("srcm", "PL!S-sd1-001-SD",
        json!({"cost": 4, "blade": 3, "hearts": [{"color": "pink", "count": 2}]}));
    state["pending_prompt"] = json!({
        "type": "opp_member_match_heart_blade",
        "source_id": "srcm",
        "ability": {"exclude_names": ["Excluded"]},
        "candidates": [
            card("strong_nomatch", "PL!S-sd1-012-SD",
                json!({"slot": "left", "cost": 9, "blade": 9, "hearts": [{"color": "blue", "count": 1}], "name_en": "Strong"})),
            card("match2", "PL!S-sd1-002-SD",
                json!({"slot": "center", "cost": 4, "blade": 3, "hearts": [{"color": "pink", "count": 1}], "name_en": "Matchy"})),
            card("excluded", "PL!S-sd1-003-SD",
                json!({"slot": "right", "cost": 4, "blade": 3, "hearts": [{"color": "pink", "count": 1}], "name_en": "Excluded"})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T231", "p1", state));
    assert_eq!(out["data"]["card_id"], "match2", "full-match opponent picked: {out}");
    assert_eq!(out["data"]["slot"], "center", "its slot sent: {out}");
}

/// bp5_discard_pay_wr_live_score pick_live: {card_id} affordable WR
/// Live; "discard" substring hijacked generic into {discard_ids}.
#[test]
fn bp5_pick_live_sends_affordable_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": true},
        {"instance_id": "e3", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "bp5_discard_pay_wr_live_score",
        "step": "pick_live",
        "choices": ["skip"],
        "candidates": [
            card("expensive", "PL!S-sd1-038-L", json!({"score": 9})),
            card("cheap", "PL!S-sd1-039-L", json!({"score": 2})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T232", "p1", state));
    assert_eq!(out["data"]["card_id"], "cheap", "affordable live: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": false},
    ]);
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T232", "p1", state2));
    assert_eq!(out2["data"]["choice"], "skip", "none affordable -> skip: {out2}");
}

/// activated_discard_trigger_on_enter: {card_id} eligible candidate;
/// generic discard-substring sent whole-hand {discard_ids} -> throw.
#[test]
fn activated_discard_trigger_sends_card_id() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "activated_discard_trigger_on_enter",
        "group": "μ's", "max_cost": 2,
        "candidates": [
            card("elig", "PL!S-sd1-002-SD", json!({"cost": 2, "blade": 5, "score": 5})),
            card("elig2", "PL!S-sd1-006-SD", json!({"cost": 1, "blade": 0, "score": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T233", "p1", state));
    assert_eq!(out["data"]["card_id"], "elig", "strongest eligible: {out}");
}

/// pb2_printemps_cost_mode: hand<2 loops on discard2 forever; wait2
/// is legal with 2 other active Printemps.
#[test]
fn pb2_printemps_cost_mode_waits_when_hand_short() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("only", "PL!S-sd1-001-SD", json!({})),
    ]);
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-002-SD", json!({"subunit": "Printemps", "active": false}));
    state["players"]["p1"]["stage"]["left"] =
        card("p_a", "PL!S-sd1-003-SD", json!({"subunit": "Printemps", "active": true}));
    state["players"]["p1"]["stage"]["right"] =
        card("p_b", "PL!S-sd1-004-SD", json!({"subunit": "Printemps", "active": true}));
    state["pending_prompt"] = json!({
        "type": "pb2_printemps_cost_mode",
        "choices": ["discard2", "wait2"],
        "subunit": "Printemps",
        "source_id": "src",
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T234", "p1", state));
    assert_eq!(out["data"]["choice"], "wait2", "wait2 when hand short: {out}");
}

/// shuffle_named_from_waiting_pick: handler reads {card_ids} only;
/// at need==1 generic sent {card_id} -> throw loop.
#[test]
fn shuffle_named_always_sends_card_ids() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "shuffle_named_from_waiting_pick",
        "max_pick": 1,
        "candidates": [
            card("only", "PL!S-sd1-001-SD", json!({"blade": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T235", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["only"]), "card_ids even at max=1: {out}");
}

/// optional_wait_self_look_reveal: confirm declines when hand cannot
/// pay discard; discard step sends exact discard_ids.
#[test]
fn wait_self_look_reveal_gates_on_hand() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([]);
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_look_reveal",
        "choices": ["yes", "no"],
        "ability": {"discard": 1},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T236", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "empty hand -> no: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({"blade": 1})),
        card("h2", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
    ]);
    state2["pending_prompt"] = json!({
        "type": "optional_wait_self_look_reveal",
        "step": "discard",
        "discard_count": 1,
        "ability": {"discard": 1},
        "responder": "p1", "owner": "p1",
    });
    let out2 = pick_action(&mut cache, &req("T236", "p1", state2));
    assert_eq!(out2["data"]["discard_ids"], json!(["h2"]), "exact discard step: {out2}");
}

/// optional_wr_members_deck_bottom_milestones pick_members: subset-sum
/// to a milestone cost; strongest-N buried cards for no reward.
#[test]
fn wr_deck_bottom_milestones_subset_sum() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_wr_members_deck_bottom_milestones",
        "step": "pick_members",
        "max_pick": 2,
        "milestones": {"6": {"type": "draw_cards", "count": 1}},
        "candidates": [
            card("c3a", "PL!S-sd1-001-SD", json!({"cost": 3})),
            card("c3b", "PL!S-sd1-002-SD", json!({"cost": 3})),
            card("c5", "PL!S-sd1-003-SD", json!({"cost": 5})),
            card("c9", "PL!S-sd1-004-SD", json!({"cost": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T237", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["c3a", "c3b"]), "3+3 hits milestone 6: {out}");
}

/// maki_reveal5_choose_color: all-5 must match; pick the most
/// heart-prevalent color (generic deficit pick fizzled + milled 5).
#[test]
fn maki_reveal5_picks_most_prevalent_color() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({"hearts": [{"color": "pink", "count": 3}]})),
        card("h2", "PL!S-sd1-002-SD", json!({"hearts": [{"color": "pink", "count": 2}, {"color": "yellow", "count": 1}]})),
    ]);
    state["pending_prompt"] = json!({
        "type": "maki_reveal5_choose_color",
        "choices": ["pink", "yellow"],
        "ability": {"heart_choices": ["pink", "yellow"]},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T238", "p1", state));
    assert_eq!(out["data"]["choice"], "pink", "most prevalent color: {out}");
}

/// pb2_pick_toggle_printemps: prefer a currently-Waited candidate so
/// successive toggles alternate members instead of net-zeroing one.
#[test]
fn pb2_toggle_prefers_waited_candidate() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited_m", "PL!S-sd1-001-SD", json!({"active": false, "blade": 0, "score": 0}));
    state["players"]["p1"]["stage"]["center"] =
        card("active_m", "PL!S-sd1-012-SD", json!({"active": true, "blade": 9, "score": 9}));
    state["pending_prompt"] = json!({
        "type": "pb2_pick_toggle_printemps",
        "step": "toggle",
        "remaining": 2,
        "candidates": [
            card("active_m", "PL!S-sd1-012-SD", json!({"slot": "center", "blade": 9, "score": 9})),
            card("waited_m", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 0, "score": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T239", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "waited candidate toggled first: {out}");
}

/// player_choice_wr_members_deck_bottom: pick_player must target a WR
/// with Members (handler throws on empty); pick_members buries weakest.
#[test]
fn player_choice_wr_bottom_picks_opponent_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([]);
    state["players"]["p2"]["waiting_room"] = json!([
        card("opp_strong", "PL!S-sd1-012-SD", json!({"card_type_en": "Member", "blade": 9, "score": 9})),
        card("opp_weak", "PL!S-sd1-006-SD", json!({"card_type_en": "Member", "blade": 0, "score": 0, "hearts": []})),
    ]);
    state["pending_prompt"] = json!({
        "type": "player_choice_wr_members_deck_bottom",
        "step": "pick_player",
        "choices": ["self", "opp"],
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T240", "p1", state));
    assert_eq!(out["data"]["choice"], "opp", "opp has members: {out}");

    let mut state2 = base_state("main_first");
    state2["pending_prompt"] = json!({
        "type": "player_choice_wr_members_deck_bottom",
        "step": "pick_members",
        "max_pick": 1,
        "candidates": [
            card("opp_strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9})),
            card("opp_weak", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": []})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let _ = prompt0;
    let out2 = pick_action(&mut cache, &req("T240", "p1", state2));
    assert_eq!(out2["data"]["card_ids"], json!(["opp_weak"]), "weakest buried: {out2}");
}

/// optional_shuffle_wr_members_deck_bottom: below min_subunit matching
/// WR members the shuffle is pure loss (no blade follow-up).
#[test]
fn shuffle_wr_declines_below_min_subunit() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("a", "PL!S-sd1-001-SD", json!({"subunit": "DOLLCHESTRA"})),
        card("b", "PL!S-sd1-002-SD", json!({"subunit": "DOLLCHESTRA"})),
        card("c", "PL!S-sd1-003-SD", json!({"subunit": "DOLLCHESTRA"})),
        card("d", "PL!S-sd1-004-SD", json!({"subunit": "Cerise Bouquet"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_shuffle_wr_members_deck_bottom",
        "choices": ["yes", "no"],
        "subunit": "DOLLCHESTRA",
        "min_subunit": 15,
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T241", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "below min_subunit -> no: {out}");
}

/// bp7_confirm discard_hand_all_draw: decline when hand exceeds draw.
#[test]
fn bp7_confirm_declines_hand_dump_when_hand_bigger() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["hand"] = json!([
        card("h1", "PL!S-sd1-001-SD", json!({})),
        card("h2", "PL!S-sd1-002-SD", json!({})),
        card("h3", "PL!S-sd1-003-SD", json!({})),
        card("h4", "PL!S-sd1-004-SD", json!({})),
        card("h5", "PL!S-sd1-005-SD", json!({})),
        card("h6", "PL!S-sd1-006-SD", json!({})),
        card("h7", "PL!S-sd1-007-SD", json!({})),
        card("h8", "PL!S-sd1-008-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "bp7_confirm",
        "bp7_action": "discard_hand_all_draw",
        "choices": ["yes", "no"],
        "ability": {"draw": 6},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T242", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "8>6 -> no: {out}");
}

/// live_success_optional_mill_if_subunit: blind mill declined on thin deck.
#[test]
fn mill_if_subunit_declines_thin_deck() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["main_deck"] = json!([
        card("d1", "PL!S-sd1-001-SD", json!({})),
        card("d2", "PL!S-sd1-002-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "live_success_optional_mill_if_subunit",
        "choices": ["yes", "no"],
        "count": 4,
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T243", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "thin deck -> no: {out}");

    // Positive control: the same prompt with a deck deep enough for the mill
    // must be accepted, so the assertion above is about deck depth and not a
    // prompt the bridge never answers. "Deep enough" is the engine's own
    // threshold (it declines below 20 cards), not merely >= the mill count.
    let mut thick = base_state("main_first");
    thick["players"]["p1"]["main_deck"] = json!(
        (1..=24)
            .map(|i| card(&format!("d{i}"), "PL!S-sd1-001-SD", json!({})))
            .collect::<Vec<_>>()
    );
    thick["pending_prompt"] = json!({
        "type": "live_success_optional_mill_if_subunit",
        "choices": ["yes", "no"],
        "count": 4,
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T243b", "p1", thick));
    assert_eq!(out["data"]["choice"], "yes", "thick deck -> yes: {out}");
}

/// optional_wait_self_center_blade: decline when Center is not the
/// ability group (self would wait for zero bonus).
#[test]
fn wait_self_center_declines_wrong_center_group() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("center", "PL!N-sd1-001-SD", json!({"group": "Nijigasaki"}));
    state["players"]["p1"]["stage"]["left"] =
        card("src", "PL!S-sd1-001-SD", json!({"group": "μ's"}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_center_blade",
        "choices": ["yes", "no"],
        "source_id": "src",
        "ability": {"group": "μ's"},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T244", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "wrong center group -> no: {out}");
}

/// choose_required_heart_pair_gray: 2x(choice) must be fillable —
/// pick the most-supplied color (generic deficit pick was unfillable).
#[test]
fn gray_pair_picks_most_supplied_color() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 3}]}));
    state["players"]["p1"]["stage"]["left"] = card("m2", "PL!S-sd1-002-SD",
        json!({"hearts": [{"color": "blue", "count": 1}]}));
    state["pending_prompt"] = json!({
        "type": "choose_required_heart_pair_gray",
        "choices": ["pink", "green", "blue"],
        "ability": {"colors": ["pink", "green", "blue"]},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T245", "p1", state));
    assert_eq!(out["data"]["choice"], "pink", "most supplied: {out}");
}

/// opp_pick_stage_active: responder is the victim — sacrifice the
/// weakest own active member, not the strongest.
#[test]
fn opp_pick_stage_active_sacrifices_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("weak", "PL!S-sd1-006-SD", json!({"blade": 0, "score": 0, "hearts": [], "active": true}));
    state["players"]["p1"]["stage"]["center"] =
        card("strong", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9, "active": true}));
    state["pending_prompt"] = json!({
        "type": "opp_pick_stage_active",
        "stage_members": [
            card("strong", "PL!S-sd1-012-SD", json!({"slot": "center", "blade": 9, "score": 9, "active": true})),
            card("weak", "PL!S-sd1-006-SD", json!({"slot": "left", "blade": 0, "score": 0, "hearts": [], "active": true})),
        ],
        "responder": "p1", "owner": "p2",
    });
    let out = pick_action(&mut cache, &req("T246", "p1", state));
    assert_eq!(out["data"]["member_id"], "weak", "weakest sacrificed: {out}");
}

/// optional_reveal_live_deck_bottom_surveil pick_hand_live: bury the
/// weakest hand Live, not the strongest.
#[test]
fn reveal_surveil_buries_weakest_live() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "optional_reveal_live_deck_bottom_surveil",
        "step": "pick_hand_live",
        "candidates": [
            card("strong12", "PL!S-sd1-038-L", json!({"score": 12})),
            card("weak3", "PL!S-sd1-039-L", json!({"score": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T247", "p1", state));
    assert_eq!(out["data"]["card_id"], "weak3", "weakest live buried: {out}");
}

/// optional_success_wr_live_swap: confirm needs a WR Live to fetch
/// (else Success is sacrificed for nothing); pick weakest Success.
#[test]
fn success_swap_gates_and_picks_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("wr_member", "PL!S-sd1-001-SD", json!({"card_type_en": "Member", "group": "Nijigasaki"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_success_wr_live_swap",
        "step": "confirm",
        "choices": ["yes", "no"],
        "group": "Nijigasaki",
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T248", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "no WR Live -> no: {out}");

    let mut state2 = base_state("main_first");
    state2["pending_prompt"] = json!({
        "type": "optional_success_wr_live_swap",
        "step": "pick_success_live",
        "group": "Nijigasaki",
        "candidates": [
            card("succ12", "PL!S-sd1-038-L", json!({"score": 12})),
            card("succ3", "PL!S-sd1-039-L", json!({"score": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out2 = pick_action(&mut cache, &req("T248", "p1", state2));
    assert_eq!(out2["data"]["card_id"], "succ3", "weakest success sacrificed: {out2}");
}

/// optional_wr_member_reenter: confirm yes only with a same-name WR
/// copy; pick the weakest qualifying slot (generic strongest first).
#[test]
fn wr_reenter_picks_qualifying_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("wr_y", "PL!S-sd1-002-SD", json!({"name_en": "Yuri"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_wr_member_reenter",
        "choices": ["yes", "no"],
        "candidates": [
            card("x_strong", "PL!S-sd1-012-SD", json!({"slot": "center", "name_en": "Xena", "blade": 9, "score": 9})),
            card("y_weak", "PL!S-sd1-006-SD", json!({"slot": "left", "name_en": "Yuri", "blade": 0, "score": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T249", "p1", state));
    assert_eq!(out["data"]["choice"], "yes", "qualifying copy exists: {out}");
    assert_eq!(out["data"]["slot"], "left", "qualifying slot: {out}");
}

/// optional_wr_members_deck_bottom_hearts_blade: exact_pick subset
/// maximizing hearts reaching min_hearts (generic score-rank missed).
#[test]
fn wr_hearts_blade_picks_max_hearts_subset() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    let h = |n: i64| json!([{"color": "pink", "count": n}]);
    state["pending_prompt"] = json!({
        "type": "optional_wr_members_deck_bottom_hearts_blade",
        "step": "pick_members",
        "exact_pick": 2,
        "min_hearts": 12,
        "candidates": [
            card("a", "PL!S-sd1-001-SD", json!({"hearts": h(2), "score": 9})),
            card("b", "PL!S-sd1-002-SD", json!({"hearts": h(2), "score": 9})),
            card("c", "PL!S-sd1-003-SD", json!({"hearts": h(6), "score": 1})),
            card("d", "PL!S-sd1-004-SD", json!({"hearts": h(6), "score": 1})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T250", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["c", "d"]), "max-hearts subset: {out}");
}

/// live_start_activate_stage_live_start_ability: only members whose
/// stage dict carries a live_start ability fire; others waste it.
#[test]
fn activate_stage_ls_picks_member_with_live_start() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("strong", "PL!S-sd1-012-SD",
        json!({"blade": 9, "score": 9, "abilities": [{"trigger": "activated"}]}));
    state["players"]["p1"]["stage"]["left"] = card("weak_ls", "PL!S-sd1-006-SD",
        json!({"blade": 0, "score": 0, "abilities": [{"trigger": "live_start"}]}));
    state["pending_prompt"] = json!({
        "type": "live_start_activate_stage_live_start_ability",
        "candidates": [
            card("strong", "PL!S-sd1-012-SD", json!({"slot": "center", "blade": 9, "score": 9})),
            card("weak_ls", "PL!S-sd1-006-SD", json!({"slot": "left", "blade": 0, "score": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T251", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "live-start member slot: {out}");
}

/// player_choice_wr_live_deck_bottom_draw: opponent when offered,
/// bury opponent's strongest WR Live.
#[test]
fn wr_live_draw_picks_opponent_strongest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["waiting_room"] = json!([
        card("opp_weak", "PL!S-sd1-039-L", json!({"card_type_en": "Live", "score": 2})),
        card("opp_strong", "PL!S-sd1-038-L", json!({"card_type_en": "Live", "score": 9})),
    ]);
    state["players"]["p1"]["waiting_room"] = json!([
        card("own_live", "PL!S-sd1-040-L", json!({"card_type_en": "Live", "score": 5})),
    ]);
    state["pending_prompt"] = json!({
        "type": "player_choice_wr_live_deck_bottom_draw",
        "step": "pick_player",
        "choices": ["self", "opponent"],
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let _ = prompt0;
    let out = pick_action(&mut cache, &req("T252", "p1", state));
    assert_eq!(out["data"]["choice"], "opponent", "opponent target: {out}");

    let mut state2 = base_state("main_first");
    state2["pending_prompt"] = json!({
        "type": "player_choice_wr_live_deck_bottom_draw",
        "step": "pick_wr_live",
        "target": "p2",
        "candidates": [
            card("opp_weak", "PL!S-sd1-039-L", json!({"score": 2})),
            card("opp_strong", "PL!S-sd1-038-L", json!({"score": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out2 = pick_action(&mut cache, &req("T252", "p1", state2));
    assert_eq!(out2["data"]["card_id"], "opp_strong", "strongest opp live buried: {out2}");
}

/// live_start_center_cost_choice: wait_opp when a legal opponent
/// target exists (generic always took first choice blade).
#[test]
fn center_cost_choice_waits_opponent_when_legal() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["stage"]["left"] =
        card("opp", "PL!S-sd1-002-SD", json!({"cost": 3}));
    state["pending_prompt"] = json!({
        "type": "live_start_center_cost_choice",
        "choices": ["blade", "wait_opp"],
        "ability": {"wait_opp_max_cost": 5},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T253", "p1", state));
    assert_eq!(out["data"]["choice"], "wait_opp", "legal target -> wait: {out}");
}

/// mill_fill_wr_optional_live_deck_top: skip worthless milled Lives
/// instead of blindly surfacing the strongest.
#[test]
fn mill_fill_skips_worthless_lives() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "mill_fill_wr_optional_live_deck_top",
        "choices": ["skip", "m1"],
        "candidates": [
            card("m1", "PL!S-sd1-039-L", json!({"score": 1})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T254", "p1", state));
    assert_eq!(out["data"]["choice"], "skip", "worthless -> skip: {out}");
}

/// optional_position_change_all_muse: swap only when it upgrades
/// Center (strong member stays center otherwise).
#[test]
fn position_change_all_only_when_upgrade() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("strong_center", "PL!S-sd1-012-SD", json!({"blade": 9, "score": 9}));
    state["pending_prompt"] = json!({
        "type": "optional_position_change_all_muse",
        "choices": ["yes", "no"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T255", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "empty left -> no swap: {out}");
}

/// waive_required_heart_color: waive the color the source Live most
/// lacks relative to stage supply (generic least-supplied was waste).
#[test]
fn waive_heart_picks_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 2}, {"color": "green", "count": 3}]}));
    state["players"]["p1"]["live_zone"] = json!([
        card("srclive", "PL!S-sd1-038-L", json!({"required_hearts": [{"color": "pink", "count": 3}]})),
    ]);
    state["pending_prompt"] = json!({
        "type": "waive_required_heart_color",
        "source_id": "srclive",
        "choices": ["pink", "green", "blue"],
        "ability": {"colors": ["pink", "green", "blue"]},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T256", "p1", state));
    assert_eq!(out["data"]["choice"], "pink", "deficit color waived: {out}");
}

/// pb2_pick_hand_success_swap pick_success: weakest Success taken
/// (generic strongest sacrificed the best success progress).
#[test]
fn pb2_pick_success_takes_weakest() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pb2_pick_hand_success_swap",
        "step": "pick_success",
        "candidates": [
            card("succ12", "PL!S-sd1-038-L", json!({"score": 12})),
            card("succ3", "PL!S-sd1-039-L", json!({"score": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T257", "p1", state));
    assert_eq!(out["data"]["card_id"], "succ3", "weakest success taken: {out}");
}

/// player_choice: opponent-targeted branch beats self-targeted
/// (generic always took first choice).
#[test]
fn player_choice_picks_opponent_branch() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "player_choice",
        "choices": ["self", "opponent"],
        "ability": {"choices": {
            "self": {"effect": {"type": "look_top_optional_wr", "target": "self"}},
            "opponent": {"effect": {"type": "look_top_optional_wr", "target": "opponent"}}
        }},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T258", "p1", state));
    assert_eq!(out["data"]["choice"], "opponent", "opponent branch: {out}");
}

/// live_cost_from_subunit_pick: highest-cost slot (cost-1 >= 10
/// grants the bonus heart; generic -cost ranking inverted it).
#[test]
fn live_cost_pick_sends_highest_cost_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "live_cost_from_subunit_pick",
        "candidates": [
            card("cheap", "PL!S-sd1-001-SD", json!({"slot": "left", "cost": 3, "blade": 2})),
            card("pricey", "PL!S-sd1-002-SD", json!({"slot": "right", "cost": 12, "blade": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T259", "p1", state));
    assert_eq!(out["data"]["slot"], "right", "highest cost slot: {out}");
}

/// bp7_pick_slot heart mode (bp8:heart_times): max-deficit color vs
/// source Live needs (generic least-supplied wasted the grant).
#[test]
fn bp7_heart_mode_picks_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "blue", "count": 1}]}));
    state["players"]["p1"]["live_zone"] = json!([
        card("srclive", "PL!S-sd1-038-L", json!({"required_hearts": [{"color": "blue", "count": 2}]})),
    ]);
    state["pending_prompt"] = json!({
        "type": "bp7_pick_slot",
        "bp7_action": "bp8:heart_times",
        "source_id": "srclive",
        "choices": ["pink", "blue"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T260", "p1", state));
    assert_eq!(out["data"]["choice"], "blue", "deficit color: {out}");
}

/// pos_change_opp_front_pick: highest-cost opponent slot (generic
/// -cost ranking inverted the intended pick).
#[test]
fn pos_change_opp_picks_highest_cost() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pos_change_opp_front_pick",
        "front_slot": "center",
        "candidates": [
            card("cheap", "PL!S-sd1-002-SD", json!({"slot": "right", "cost": 3, "blade": 3})),
            card("pricey", "PL!S-sd1-001-SD", json!({"slot": "left", "cost": 9, "blade": 0})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T261", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "highest cost slot: {out}");
}

/// activated_pick_on_enter_ability: first UNCONDITIONAL on-enter
/// ability (generic always sent index "0").
#[test]
fn activated_pick_skips_conditional_first() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "activated_pick_on_enter_ability",
        "choices": ["0", "1"],
        "on_enter": [
            {"trigger": "on_enter", "condition": {"type": "x"}, "effect": {"type": "draw"}},
            {"trigger": "on_enter", "effect": {"type": "draw"}}
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T262", "p1", state));
    assert_eq!(out["data"]["choice"], "1", "unconditional index: {out}");
}

/// optional_wait_self_add_wr: decline when WR has no matching card
/// (yes waited self for nothing).
#[test]
fn wait_self_add_wr_declines_without_match() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["waiting_room"] = json!([
        card("wr_other", "PL!S-sd1-001-SD", json!({"card_type_en": "Member", "group": "Aqours"})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_add_wr",
        "choices": ["yes", "no"],
        "ability": {"group": "μ's", "filter": "member"},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T263", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "no WR match -> no: {out}");
}

/// optional_wait_self_energy_subunit: decline at subunit count 1
/// (waiting self to gain only its own +1 energy is a bad trade).
#[test]
fn wait_self_energy_declines_at_count_one() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"subunit": "Printemps"}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_energy_subunit",
        "choices": ["yes", "no"],
        "ability": {"subunit": "Printemps"},
        "source_id": "src",
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T264", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "count 1 -> no: {out}");
}

/// optional_wait_members_draw confirm: decline when only the source
/// is on stage (nothing else to wait for the draw).
#[test]
fn wait_members_draw_declines_solo_source() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"active": true}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_members_draw",
        "choices": ["yes", "no"],
        "source_id": "src",
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T265", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "solo source -> no: {out}");
}

/// opponent_choice: avoid responder-discard branches (us as responder).
#[test]
fn opponent_choice_avoids_responder_discard() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "opponent_choice",
        "choices": ["opp_discard", "opp_draw"],
        "ability": {"choices": {
            "opp_discard": {"effect": {"type": "discard_from_hand", "who": "responder"}},
            "opp_draw": {"effect": {"type": "draw_cards"}}
        }},
        "responder": "p2", "owner": "p1",
    });
    state["players"]["p1"]["hand"] = json!([]);
    let out = pick_action(&mut cache, &req("T266", "p2", state));
    assert_ne!(out["data"]["choice"], "opp_discard", "discard branch avoided: {out}");
    assert_eq!(out["data"]["choice"], "opp_draw", "draw branch picked: {out}");
}

/// sbp5_pick_saint_snow_position: strongest NON-Center candidate
/// (picking Center demotes it via mover order).
#[test]
fn saint_snow_position_picks_side_member() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "sbp5_pick_saint_snow_position",
        "candidates": [
            card("center_strong", "PL!S-sd1-001-SD", json!({"slot": "center", "blade": 9, "score": 9})),
            card("left_weak", "PL!S-sd1-002-SD", json!({"slot": "left", "blade": 1, "score": 1})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T267", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "side member promoted: {out}");
}

/// optional_pay_energy_live_success: decline expensive flat +1 score.
#[test]
fn pay_energy_live_success_declines_expensive() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["energy_zone"] = json!([
        {"instance_id": "e1", "active": true},
        {"instance_id": "e2", "active": true},
        {"instance_id": "e3", "active": true},
        {"instance_id": "e4", "active": true},
        {"instance_id": "e5", "active": true},
        {"instance_id": "e6", "active": true},
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_pay_energy_live_success",
        "choices": ["yes", "no"],
        "pay_cost": 6,
        "ability": {"cost": 6},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T268", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "6 energy for +1 declined: {out}");
}

/// optional_wait_subunit_opp_active: decline when opponent has no
/// active member (own member waited for zero benefit).
#[test]
fn wait_subunit_opp_declines_without_opp_active() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("own", "PL!S-sd1-001-SD", json!({"subunit": "BiBi", "active": true}));
    state["players"]["p2"]["stage"]["left"] =
        card("opp_waited", "PL!S-sd1-002-SD", json!({"active": false}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_subunit_opp_active",
        "choices": ["yes", "no"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T269", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "no active opp -> no: {out}");
}

/// optional_wait_self_surveil: decline on deck <= 1 (handler waits
/// self before the bail-out).
#[test]
fn wait_self_surveil_declines_thin_deck() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["main_deck"] = json!([
        card("only", "PL!S-sd1-001-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_surveil",
        "choices": ["yes", "no"],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T270", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "deck<=1 -> no: {out}");
}

/// optional_wait_self plain: decline when then-value < source
/// contribution (hearts+blade lost by waiting).
#[test]
fn wait_self_declines_when_then_below_contribution() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("src", "PL!S-sd1-001-SD",
        json!({"blade": 2, "hearts": [{"color": "pink", "count": 3}]}));
    state["pending_prompt"] = json!({
        "type": "optional_wait_self",
        "choices": ["yes", "no"],
        "source_id": "src",
        "ability": {"then": {"type": "grant_bonus_hearts", "hearts": [{"color": "purple", "count": 1}]}},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T271", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "then 1 < contribution 5: {out}");
}

/// optional_unstack_toggle_subunit: decline when no other subunit
/// member is on stage (unstack would be pure loss).
#[test]
fn unstack_toggle_declines_without_target() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"subunit": "Printemps"}));
    state["pending_prompt"] = json!({
        "type": "optional_unstack_toggle_subunit",
        "choices": ["yes", "no"],
        "subunit": "Printemps",
        "source_id": "src",
        "stacked": [{"instance_id": "stk1", "card_no": "PL!S-sd1-002-SD"}],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T272", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "no toggle target -> no: {out}");
}

/// optional_wait_self_draw_discard_unless_baton: mismatch + thin hand
/// declines (forced discard would burn a real card).
#[test]
fn wait_draw_discard_declines_mismatch_thin_hand() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("src", "PL!S-sd1-001-SD", json!({"baton_from_subunit": "BiBi"}));
    state["players"]["p1"]["hand"] = json!([
        card("only", "PL!S-sd1-002-SD", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_wait_self_draw_discard_unless_baton",
        "choices": ["yes", "no"],
        "source_id": "src",
        "ability": {"batonsubunit": "Printemps"},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T273", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "mismatch + hand 1 -> no: {out}");
}

/// live_start_wr_group_member_count_pick_heart: bonus hearts land on
/// the strongest ACTIVE member (generic picked the Waited one).
#[test]
fn wr_group_hearts_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] =
        card("act", "PL!S-sd1-001-SD", json!({"active": true, "blade": 1, "cost": 3}));
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-002-SD", json!({"active": false, "blade": 4, "cost": 2}));
    state["pending_prompt"] = json!({
        "type": "live_start_wr_group_member_count_pick_heart",
        "candidates": [
            card("waited", "PL!S-sd1-002-SD", json!({"slot": "left", "blade": 4, "cost": 2})),
            card("act", "PL!S-sd1-001-SD", json!({"slot": "center", "blade": 1, "cost": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T274", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "active slot granted: {out}");
}

/// live_start_edel_note_dual_pick_buff step1: blade to strongest
/// ACTIVE Edel Note (generic landed it on the Waited strongest).
#[test]
fn edel_dual_step1_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["right"] =
        card("waited", "PL!S-sd1-001-SD", json!({"active": false, "blade": 4, "cost": 1}));
    state["players"]["p1"]["stage"]["left"] =
        card("act", "PL!S-sd1-002-SD", json!({"active": true, "blade": 2, "cost": 2}));
    state["pending_prompt"] = json!({
        "type": "live_start_edel_note_dual_pick_buff",
        "step": 1,
        "candidates": [
            card("waited", "PL!S-sd1-001-SD", json!({"slot": "right", "blade": 4, "cost": 1})),
            card("act", "PL!S-sd1-002-SD", json!({"slot": "left", "blade": 2, "cost": 2})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T275", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "active slot: {out}");
}

/// cl1_pick_stage_member_blade: blade to strongest ACTIVE member.
#[test]
fn cl1_blade_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-001-SD", json!({"active": false, "blade": 3, "cost": 2}));
    state["players"]["p1"]["stage"]["center"] =
        card("act", "PL!S-sd1-002-SD", json!({"active": true, "blade": 1, "cost": 8}));
    state["pending_prompt"] = json!({
        "type": "cl1_pick_stage_member_blade",
        "candidates": [
            card("waited", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 3, "cost": 2})),
            card("act", "PL!S-sd1-002-SD", json!({"slot": "center", "blade": 1, "cost": 8})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T276", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "active slot: {out}");
}

/// sbp5_pick_stage_member_blade: blade to strongest ACTIVE member.
#[test]
fn sbp5_blade_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-001-SD", json!({"active": false, "blade": 3, "cost": 1}));
    state["players"]["p1"]["stage"]["center"] =
        card("act", "PL!S-sd1-002-SD", json!({"active": true, "blade": 2, "cost": 7}));
    state["pending_prompt"] = json!({
        "type": "sbp5_pick_stage_member_blade",
        "candidates": [
            card("waited", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 3, "cost": 1})),
            card("act", "PL!S-sd1-002-SD", json!({"slot": "center", "blade": 2, "cost": 7})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T277", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "active slot: {out}");
}

/// pr_vol9_wait_opp_max_blade: highest ORIGINAL blade opponent slot
/// (generic -cost ranking inverted it).
#[test]
fn pr_vol9_waits_highest_blade_opponent() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["pending_prompt"] = json!({
        "type": "pr_vol9_wait_opp_max_blade",
        "candidates": [
            card("b2", "PL!S-sd1-002-SD", json!({"slot": "right", "blade": 2, "cost": 1})),
            card("b3", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 3, "cost": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T278", "p1", state));
    assert_eq!(out["data"]["slot"], "left", "highest blade slot: {out}");
}

/// treat_pick_group_member_hearts_as: treatment to strongest ACTIVE
/// member (Waited member's hearts do not count).
#[test]
fn treat_hearts_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-001-SD", json!({"active": false, "blade": 3, "cost": 1}));
    state["players"]["p1"]["stage"]["center"] =
        card("act", "PL!S-sd1-002-SD", json!({"active": true, "blade": 2, "cost": 3}));
    state["pending_prompt"] = json!({
        "type": "treat_pick_group_member_hearts_as",
        "candidates": [
            card("waited", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 3, "cost": 1})),
            card("act", "PL!S-sd1-002-SD", json!({"slot": "center", "blade": 2, "cost": 3})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T279", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "active slot: {out}");
}

/// optional_wr_member_deck_top_blade pick_stage_blade: blade to
/// strongest ACTIVE member.
#[test]
fn deck_top_blade_picks_active_slot() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["left"] =
        card("waited", "PL!S-sd1-001-SD", json!({"active": false, "blade": 4, "cost": 1}));
    state["players"]["p1"]["stage"]["center"] =
        card("act", "PL!S-sd1-002-SD", json!({"active": true, "blade": 1, "cost": 4}));
    state["pending_prompt"] = json!({
        "type": "optional_wr_member_deck_top_blade",
        "step": "pick_stage_blade",
        "candidates": [
            card("waited", "PL!S-sd1-001-SD", json!({"slot": "left", "blade": 4, "cost": 1})),
            card("act", "PL!S-sd1-002-SD", json!({"slot": "center", "blade": 1, "cost": 4})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T280", "p1", state));
    assert_eq!(out["data"]["slot"], "center", "active slot: {out}");
}

/// bp5_pick_kasumi_reveal: most distinct heart colors on the picked
/// card (templates resolved by card_no; summaries hide hearts).
#[test]
fn kasumi_reveal_picks_most_distinct_colors() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    // sd1-005: 1 heart color (blade 1); sd1-001: 3 heart colors.
    // Summary overrides make the 1-color card look stronger.
    state["pending_prompt"] = json!({
        "type": "bp5_pick_kasumi_reveal",
        "candidates": [
            card("one_color", "PL!-sd1-005-SD", json!({"blade": 9, "score": 9, "cost": 1})),
            card("three_color", "PL!-sd1-001-SD", json!({"blade": 0, "score": 0, "cost": 9})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T281", "p1", state));
    assert_eq!(out["data"]["card_id"], "three_color", "3 distinct colors: {out}");
}

/// optional_named_live_zone_from_hand: decline when live storage is
/// full (handler throws 'Live storage is full' — the last throw-loop).
#[test]
fn named_live_zone_declines_when_full() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["live_zone"] = json!([
        card("z1", "PL!S-sd1-038-L", json!({})),
        card("z2", "PL!S-sd1-039-L", json!({})),
        card("z3", "PL!S-sd1-040-L", json!({})),
    ]);
    state["pending_prompt"] = json!({
        "type": "optional_named_live_zone_from_hand",
        "choices": ["yes", "no"],
        "candidates": [card("hand_live", "PL!S-sd1-038-L", json!({}))],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T282", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "storage full -> no: {out}");
}

/// bp5_wait_self_opp_exact_blade: don't wait a heart-contributing
/// source for a weak exact-blade target.
#[test]
fn exact_blade_declines_when_source_hearts_matter() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("src", "PL!S-sd1-001-SD",
        json!({"active": true, "hearts": [{"color": "pink", "count": 3}]}));
    state["players"]["p2"]["stage"]["left"] =
        card("opp", "PL!S-sd1-002-SD", json!({"active": true, "blade": 4, "cost": 2}));
    state["pending_prompt"] = json!({
        "type": "bp5_wait_self_opp_exact_blade",
        "choices": ["yes", "no"],
        "exact_blade": 4,
        "source_id": "src",
        "responder": "p1", "owner": "p1",
    });
    let prompt0 = state["pending_prompt"].clone();
    let out = pick_action(&mut cache, &req("T283", "p1", state));
    assert_eq!(out["data"]["choice"], "no", "source hearts matter -> no: {out}");

    let mut state2 = base_state("main_first");
    state2["players"]["p1"]["stage"]["center"] = card("src", "PL!S-sd1-001-SD",
        json!({"active": true, "hearts": []}));
    state2["players"]["p2"]["stage"]["left"] =
        card("opp", "PL!S-sd1-002-SD", json!({"active": true, "blade": 4, "cost": 2}));
    state2["pending_prompt"] = prompt0;
    let out2 = pick_action(&mut cache, &req("T283", "p1", state2));
    assert_eq!(out2["data"]["choice"], "yes", "heartless source -> yes: {out2}");
}

/// optional_opp_wr_members_to_deck_bottom_then_wait: bury highest-cost
/// opp WR members (denial), gated on a legal wait target existing.
#[test]
fn opp_wr_bottom_picks_highest_cost() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p2"]["stage"]["left"] =
        card("opp", "PL!S-sd1-002-SD", json!({"active": true, "blade": 2}));
    state["pending_prompt"] = json!({
        "type": "optional_opp_wr_members_to_deck_bottom_then_wait",
        "choices": ["yes", "skip"],
        "need": 3,
        "max_blade": 3,
        "candidates": [
            card("a", "PL!S-sd1-001-SD", json!({"cost": 9, "blade": 1})),
            card("b", "PL!S-sd1-002-SD", json!({"cost": 2, "blade": 6})),
            card("c", "PL!S-sd1-003-SD", json!({"cost": 2, "blade": 5})),
            card("d", "PL!S-sd1-004-SD", json!({"cost": 3, "blade": 4})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T284", "p1", state));
    assert_eq!(out["data"]["card_ids"], json!(["a", "d", "b"]), "highest costs buried: {out}");
}

/// surveil_pick_one_deck_top: heart-fit beats raw score (look_cards
/// full dicts; template needs resolved by card_no).
#[test]
fn surveil_pick_one_prefers_heart_fit() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 3}, {"color": "yellow", "count": 3}, {"color": "purple", "count": 2}]}));
    state["pending_prompt"] = json!({
        "type": "surveil_pick_one_deck_top",
        "look_cards": [
            card("strong_unfit", "PL!-pb2-039-L", json!({"score": 6})),
            card("fit", "PL!-pb2-038-L", json!({"score": 5})),
        ],
        "candidates": [
            card("strong_unfit", "PL!-pb2-039-L", json!({"score": 6})),
            card("fit", "PL!-pb2-038-L", json!({"score": 5})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T285", "p1", state));
    assert_eq!(out["data"]["card_id"], "fit", "heart-fit live on top: {out}");
}

/// live_success_pick_yell_deck_top: heart-match bonus beats raw score.
#[test]
fn yell_deck_top_prefers_heart_fit() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 3}, {"color": "yellow", "count": 3}, {"color": "purple", "count": 2}]}));
    state["pending_prompt"] = json!({
        "type": "live_success_pick_yell_deck_top",
        "choices": ["pick", "skip"],
        "candidates": [
            card("strong_unfit", "PL!-pb2-039-L", json!({"score": 6})),
            card("fit", "PL!-pb2-038-L", json!({"score": 5})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T286", "p1", state));
    assert_eq!(out["data"]["card_id"], "fit", "heart-fit live: {out}");
}

/// bp5_wr_live_deck_position: heart-fit beats raw score for the
/// 4th-from-top slot.
#[test]
fn wr_live_deck_position_prefers_heart_fit() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 3}, {"color": "yellow", "count": 3}, {"color": "purple", "count": 2}]}));
    state["pending_prompt"] = json!({
        "type": "bp5_wr_live_deck_position",
        "candidates": [
            card("strong_unfit", "PL!-pb2-039-L", json!({"score": 6})),
            card("fit", "PL!-pb2-038-L", json!({"score": 5})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T287", "p1", state));
    assert_eq!(out["data"]["card_id"], "fit", "heart-fit live positioned: {out}");
}

/// choose_heart_mus_member: max requirement deficit (grant closes
/// the Live's heart gap; least-supplied wasted it).
#[test]
fn choose_heart_mus_picks_deficit_color() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 1}, {"color": "purple", "count": 2}]}));
    state["players"]["p1"]["live_zone"] = json!([
        card("srclive", "PL!S-sd1-038-L", json!({"required_hearts": [{"color": "pink", "count": 2}]})),
    ]);
    state["pending_prompt"] = json!({
        "type": "choose_heart_mus_member",
        "choices": ["pink", "yellow", "purple"],
        "ability": {"heart_choices": ["pink", "yellow", "purple"]},
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T288", "p1", state));
    assert_eq!(out["data"]["choice"], "pink", "deficit color granted: {out}");
}

/// hs_pick_wr_live_to_zone: heart-fit beats raw score for the scarce
/// live-zone slot.
#[test]
fn hs_wr_live_zone_prefers_heart_fit() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["players"]["p1"]["stage"]["center"] = card("m1", "PL!S-sd1-001-SD",
        json!({"hearts": [{"color": "pink", "count": 3}, {"color": "yellow", "count": 3}, {"color": "purple", "count": 2}]}));
    state["pending_prompt"] = json!({
        "type": "hs_pick_wr_live_to_zone",
        "candidates": [
            card("strong_unfit", "PL!-pb2-039-L", json!({"score": 6})),
            card("fit", "PL!-pb2-038-L", json!({"score": 5})),
        ],
        "responder": "p1", "owner": "p1",
    });
    let out = pick_action(&mut cache, &req("T289", "p1", state));
    assert_eq!(out["data"]["card_id"], "fit", "heart-fit live zoned: {out}");
}

#[test]
fn finished_state_errors() {
    let mut cache = cache();
    let mut state = base_state("main_first");
    state["status"] = json!("finished");
    let out = pick_action(&mut cache, &req("T9", "p1", state));
    assert_eq!(out["error"], "finished", "out: {out}");
}
