//! lltcgweb bridge service: NDJSON stdin/stdout bot for PHP-refereed games.
//!
//! Protocol (one JSON object per line, both directions):
//!   request  `{"room_id","seat","bot","seed","state":{...php filtered...},
//!               "our_main":[60 card_nos],"our_energy":[12],
//!               "opp_main":[...]|null,"opp_energy":[...]|null,
//!               "feedback":{...}|null}`
//!   response `{"type":"play_member","data":{...},"meta":{...}}`
//!            `{"error":"...","meta":{...}}`
//!   control  `{"ping":true}` -> `{"pong":true}`
//!            `{"reset_room":"ROOM"}` -> `{"ok":true}` (evict per-room cache)
//!
//! Run from the `engine/` directory (card DB path is `../cards/cards.json`)
//! or pass `--cards <path>`. Diagnostics go to stderr; stdout stays pure
//! NDJSON so a harness can spawn this once per benchmark session.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use rabuka_engine::game::llcg::{pick_action, BridgeRequest, RoomCache};

fn main() {
    let _ = env_logger::try_init();
    let mut cards_path: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--cards" {
            cards_path = args.next().map(PathBuf::from);
        }
    }
    let path = cards_path.unwrap_or_else(|| {
        let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        p.push("../../cards/cards.json");
        p
    });
    let mut cache = match RoomCache::new(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("llcg_bridge: {e}");
            std::process::exit(2);
        }
    };
    eprintln!("llcg_bridge: ready (cards {})", path.display());

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    let mut line = String::new();
    loop {
        line.clear();
        let n = match stdin.lock().read_line(&mut line) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("llcg_bridge: read error {e}");
                break;
            }
        };
        if n == 0 {
            break;
        }
        let out: serde_json::Value = match serde_json::from_str::<serde_json::Value>(line.trim()) {
            Ok(v) => {
                if v.get("ping").and_then(serde_json::Value::as_bool) == Some(true) {
                    serde_json::json!({ "pong": true })
                } else if let Some(room) = v.get("reset_room").and_then(serde_json::Value::as_str) {
                    cache.reset_room(room);
                    serde_json::json!({ "ok": true })
                } else if let Some(rp) = v.get("replay_rust") {
                    // Differential replay (see llcg::replay_rust).
                    let bots = rp
                        .get("bots")
                        .and_then(serde_json::Value::as_object)
                        .map(|m| {
                            (
                                m.get("p1").and_then(serde_json::Value::as_str).unwrap_or("v18").to_string(),
                                m.get("p2").and_then(serde_json::Value::as_str).unwrap_or("v15").to_string(),
                            )
                        })
                        .unwrap_or_else(|| ("v18".into(), "v15".into()));
                    let list_of = |k: &str| -> Vec<String> {
                        rp[k].as_array().map_or_else(Vec::new, |a| {
                            a.iter()
                                .filter_map(serde_json::Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                    };
                    let our_main = list_of("our_main");
                    let our_energy = list_of("our_energy");
                    let opp_main = list_of("opp_main");
                    let opp_energy = list_of("opp_energy");
                    rabuka_engine::game::llcg::replay_rust(
                        &mut cache,
                        &rp["state"],
                        rp["seat"].as_str().unwrap_or("p1"),
                        rp["seed"].as_u64().unwrap_or(11),
                        bots,
                        rp["actions"].as_array().map_or(&[], |a| a.as_slice()),
                        &our_main,
                        &our_energy,
                        if opp_main.is_empty() { None } else { Some(opp_main.as_slice()) },
                        if opp_energy.is_empty() { None } else { Some(opp_energy.as_slice()) },
                    )
                } else if v.get("outcome").is_some() {
                    // Differential-testing diagnostic: Rust-model outcome
                    // of the bot's pick (see llcg::outcome_summary).
                    match BridgeRequest::from_json(&v["outcome"]) {
                        Ok(req) => rabuka_engine::game::llcg::outcome_summary(&mut cache, &req),
                        Err(e) => serde_json::json!({ "error": e }),
                    }
                } else {
                    match BridgeRequest::from_json(&v) {
                        Ok(req) => pick_action(&mut cache, &req),
                        Err(e) => serde_json::json!({ "error": e }),
                    }
                }
            }
            Err(e) => serde_json::json!({ "error": format!("bad json: {e}") }),
        };
        let mut s = out.to_string();
        s.push('\n');
        if stdout.write_all(s.as_bytes()).is_err() {
            break;
        }
        let _ = stdout.flush();
    }
}
