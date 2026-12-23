//! parity_dump -- Rust side of the Rust/C differential oracle.
//!
//! Contract: `docs/PARITY_HARNESS_DESIGN.md`. The C twin is
//! `engine_c_wip/tools/parity_dump.c`; both emit normalized JSON Lines:
//!
//! ```json
//! {"seq":0,"kind":"setup","action":"setup","state":{...}}
//! {"seq":1,"kind":"state","action":"pass","state":{...}}
//! ```
//!
//! Setup is the PRODUCTION path (`build_two_decks` + `setup_game`), not the
//! test shims (§6 of the design). Neither engine shuffles in dump mode: the
//! deck file order is the deck order, so both sides deal the same cards even
//! though they do not share an RNG (§7).
//!
//! Script actions (one per line, `#` comments):
//!   rps <p1> <p2>          rock|paper|scissors
//!   attacker first|second
//!   mulligan skip
//!   play <card_no> <area>  0=left 1=center 2=right
//!   pass
//!   end_turn
//!
//! Usage:
//!   cargo run --bin parity_dump -- --deck1 FILE --deck2 FILE \
//!       [--seed N] [--script FILE] [--out FILE] [--cards PATH]

use rabuka_engine::card_loader;
use rabuka_engine::game_setup::{self, Action, ActionType};
use rabuka_engine::game_state::{GameResult, GameState, Phase};
use rabuka_engine::player::Player;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::Arc;

fn fail(msg: &str) -> ! {
    eprintln!("parity_dump: {}", msg);
    std::process::exit(2);
}

struct Args {
    deck1: String,
    deck2: String,
    script: Option<String>,
    out: Option<String>,
    cards: String,
}

fn parse_args() -> Args {
    let mut a = Args {
        deck1: String::new(),
        deck2: String::new(),
        script: None,
        out: None,
        cards: "../cards/cards.json".to_string(),
    };
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        let need = |i: usize| -> String {
            argv.get(i + 1)
                .cloned()
                .unwrap_or_else(|| fail(&format!("{} needs a value", argv[i])))
        };
        match argv[i].as_str() {
            "--deck1" => { a.deck1 = need(i); i += 2; }
            "--deck2" => { a.deck2 = need(i); i += 2; }
            "--script" => { a.script = Some(need(i)); i += 2; }
            "--out" => { a.out = Some(need(i)); i += 2; }
            "--cards" => { a.cards = need(i); i += 2; }
            // Accepted for CLI symmetry with the C tool; nothing in this bin
            // consumes randomness (no shuffle, forced ceremony).
            "--seed" => { let _ = need(i); i += 2; }
            other => fail(&format!("unknown argument {}", other)),
        }
    }
    if a.deck1.is_empty() || a.deck2.is_empty() {
        fail("usage: parity_dump --deck1 FILE --deck2 FILE [--seed N] [--script FILE] [--out FILE]");
    }
    a
}

/// Deck file: `QTY CARD_NO` (also `QTYx CARD_NO`), `#` and `//` comments.
/// Deliberately the same grammar as the C tool so both engines read the same
/// card list from the same file.
fn load_deck(path: &str) -> Vec<String> {
    let content = std::fs::read_to_string(path)
        .unwrap_or_else(|e| fail(&format!("cannot read deck {}: {}", path, e)));
    let mut out = Vec::new();
    for raw in content.lines() {
        let mut line = raw;
        if let Some(i) = line.find('#') {
            line = &line[..i];
        }
        if let Some(i) = line.find("//") {
            line = &line[..i];
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
        let (qty, mut rest) = if digits.is_empty() {
            (1usize, line)
        } else {
            (
                digits.parse().unwrap_or(1),
                line[digits.len()..].trim_start(),
            )
        };
        if let Some(r) = rest.strip_prefix('x') {
            rest = r.trim_start();
        }
        let no = match rest.split_whitespace().next() {
            Some(no) if !no.is_empty() => no,
            _ => continue,
        };
        for _ in 0..qty {
            out.push(no.to_string());
        }
    }
    out
}

fn card_no_json(gs: &GameState, id: i16) -> Value {
    if id < 0 {
        return Value::Null;
    }
    match gs.card_database.get_card(id) {
        Some(c) => Value::String(c.card_no.to_string()),
        None => Value::String(format!("#{}", id)),
    }
}

fn bag_json(gs: &GameState, ids: &[i16]) -> Value {
    Value::Array(ids.iter().map(|&id| card_no_json(gs, id)).collect())
}

fn stage_json(gs: &GameState, p: &Player) -> Value {
    let mut areas = Vec::with_capacity(3);
    for a in 0..3 {
        areas.push(json!({
            "card": card_no_json(gs, p.stage.stage[a]),
            "under": bag_json(gs, &p.stage.under_cards[a]),
        }));
    }
    Value::Array(areas)
}

/// One player: zone bags in engine order (deck index 0 is the top).
fn player_json(gs: &GameState, p: &Player) -> Value {
    json!({
        "stage": stage_json(gs, p),
        "hand": bag_json(gs, &p.hand.cards),
        "deck": bag_json(gs, &p.main_deck.cards),
        "discard": bag_json(gs, &p.waitroom.cards),
        "energy": bag_json(gs, &p.energy_zone.cards),
        "energy_deck": bag_json(gs, &p.energy_deck.cards),
        "live": bag_json(gs, &p.live_card_zone.cards),
        "success": bag_json(gs, &p.success_live_card_zone.cards),
    })
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::RockPaperScissors => "RockPaperScissors",
        Phase::ChooseFirstAttacker => "ChooseFirstAttacker",
        Phase::MulliganFirstAttacker => "MulliganFirstAttacker",
        Phase::MulliganSecondAttacker => "MulliganSecondAttacker",
        Phase::Active => "Active",
        Phase::Energy => "Energy",
        Phase::Draw => "Draw",
        Phase::Main => "Main",
        Phase::LiveCardSetFirstAttacker => "LiveCardSetFirstAttacker",
        Phase::LiveCardSetSecondAttacker => "LiveCardSetSecondAttacker",
        Phase::FirstAttackerPerformance => "FirstAttackerPerformance",
        Phase::SecondAttackerPerformance => "SecondAttackerPerformance",
        Phase::LiveVictoryDetermination => "LiveVictoryDetermination",
    }
}

fn state_json(gs: &GameState) -> Value {
    let first: i64 = if gs.player1.is_first_attacker { 0 } else { 1 };
    let second = 1 - first;
    let winner: i64 = match gs.game_result {
        GameResult::Ongoing => -1,
        GameResult::FirstAttackerWins => first,
        GameResult::SecondAttackerWins => second,
        // No seat: a drawn game is not a win for either player.
        GameResult::Draw => -2,
    };
    json!({
        "turn": gs.turn_number,
        "phase": phase_name(gs.current_phase),
        "active": gs.active_player_index(),
        "first": first,
        "second": second,
        "winner": winner,
        "p": [player_json(gs, &gs.player1), player_json(gs, &gs.player2)],
        "queue": { "pending": gs.has_pending_choice() },
    })
}

struct Dumper {
    seq: u32,
    out: Box<dyn Write>,
}

impl Dumper {
    fn record(&mut self, kind: &str, action: &str, gs: &GameState) {
        let rec = json!({
            "seq": self.seq,
            "kind": kind,
            "action": action,
            "state": state_json(gs),
        });
        self.seq += 1;
        if writeln!(self.out, "{}", rec).is_err() {
            fail("cannot write dump");
        }
    }
}

fn find<F: Fn(&Action) -> bool>(actions: &[Action], pred: F) -> Option<Action> {
    actions.iter().find(|a| pred(a)).cloned()
}

fn action_card_no(gs: &GameState, a: &Action) -> Option<String> {
    let id = a.parameters.as_ref()?.card_id?;
    gs.card_database.get_card(id).map(|c| c.card_no.to_string())
}

fn apply(gs: &mut GameState, action: &Action) -> bool {
    match game_setup::execute_action(gs, action) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("parity_dump: action failed: {}", e);
            false
        }
    }
}

fn rps_type(name: &str) -> Option<ActionType> {
    match name {
        "rock" => Some(ActionType::RockChoice),
        "paper" => Some(ActionType::PaperChoice),
        "scissors" => Some(ActionType::ScissorsChoice),
        _ => None,
    }
}

/// Apply one script line. Returns true when the line was fully applied.
fn run_line(gs: &mut GameState, line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    match tokens.first().copied() {
        Some("rps") if tokens.len() == 3 => {
            for name in &tokens[1..3] {
                let want = match rps_type(name) {
                    Some(t) => t,
                    None => return false,
                };
                let actions = game_setup::generate_possible_actions(gs);
                let action = match find(&actions, |a| a.action_type == want) {
                    Some(a) => a,
                    None => return false,
                };
                if !apply(gs, &action) {
                    return false;
                }
            }
            true
        }
        Some("attacker") if tokens.len() == 2 => {
            let want = match tokens[1] {
                "first" => ActionType::ChooseFirstAttacker,
                "second" => ActionType::ChooseSecondAttacker,
                _ => return false,
            };
            let actions = game_setup::generate_possible_actions(gs);
            match find(&actions, |a| a.action_type == want) {
                Some(a) => apply(gs, &a),
                None => false,
            }
        }
        Some("mulligan") if tokens.len() == 2 && tokens[1] == "skip" => {
            // generate_mulligan_actions offers Confirm, not Skip; with an
            // empty selection Confirm replaces nothing, i.e. it IS the skip.
            let actions = game_setup::generate_possible_actions(gs);
            match find(&actions, |a| a.action_type == ActionType::ConfirmMulligan) {
                Some(a) => apply(gs, &a),
                None => false,
            }
        }
        Some("play") if tokens.len() == 3 => {
            let card_no = tokens[1];
            let area: usize = match tokens[2].parse() {
                Ok(v) => v,
                Err(_) => return false,
            };
            let actions = game_setup::generate_possible_actions(gs);
            let action = find(&actions, |a| {
                if a.action_type != ActionType::PlayMemberToStage {
                    return false;
                }
                if action_card_no(gs, a).as_deref() != Some(card_no) {
                    return false;
                }
                match a.parameters.as_ref() {
                    Some(p) => {
                        p.stage_area_index == Some(area as u8)
                            || p.stage_area.as_deref()
                                == Some(["left", "center", "right"][area.min(2)])
                    }
                    None => false,
                }
            });
            match action {
                Some(a) => apply(gs, &a),
                None => false,
            }
        }
        Some("pass") if tokens.len() == 1 => {
            let actions = game_setup::generate_possible_actions(gs);
            match find(&actions, |a| a.action_type == ActionType::Pass) {
                Some(a) => apply(gs, &a),
                None => false,
            }
        }
        Some("end_turn") if tokens.len() == 1 => {
            let start = gs.turn_number;
            for _ in 0..64 {
                let actions = game_setup::generate_possible_actions(gs);
                let action = match find(&actions, |a| a.action_type == ActionType::Pass) {
                    Some(a) => a,
                    None => break,
                };
                if !apply(gs, &action) {
                    return false;
                }
                game_setup::settle_single_player_state(gs);
                if gs.turn_number != start {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

fn main() {
    let args = parse_args();

    let cards = match card_loader::CardLoader::load_cards_from_file(std::path::Path::new(
        &args.cards,
    )) {
        Ok(c) => c,
        Err(e) => fail(&format!("failed to load cards: {}", e)),
    };
    let mut card_database = Arc::new(rabuka_engine::card::CardDatabase::load_or_create(cards));

    let numbers1 = load_deck(&args.deck1);
    let numbers2 = load_deck(&args.deck2);
    let (deck1, deck2) = match game_setup::build_two_decks(&mut card_database, &numbers1, &numbers2)
    {
        Ok(d) => d,
        Err(e) => fail(&format!("failed to build decks: {}", e)),
    };

    // NO SHUFFLE in dump mode (§7): the deck file order is the deck order.
    let mut p1 = Player::new("p1".to_string(), "Player 1".to_string(), true);
    let mut p2 = Player::new("p2".to_string(), "Player 2".to_string(), false);
    p1.set_main_deck(deck1.main_deck);
    p1.set_energy_deck(deck1.energy_deck);
    p2.set_main_deck(deck2.main_deck);
    p2.set_energy_deck(deck2.energy_deck);

    let mut gs = GameState::new(p1, p2, card_database);
    game_setup::setup_game(&mut gs);

    let out: Box<dyn Write> = match &args.out {
        Some(path) => Box::new(
            std::fs::File::create(path)
                .unwrap_or_else(|e| fail(&format!("cannot write {}: {}", path, e))),
        ),
        None => Box::new(std::io::stdout()),
    };
    let mut dumper = Dumper { seq: 0, out };
    dumper.record("setup", "setup", &gs);

    if let Some(script) = &args.script {
        let content = std::fs::read_to_string(script)
            .unwrap_or_else(|e| fail(&format!("cannot read script {}: {}", script, e)));
        for raw in content.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let ok = run_line(&mut gs, line);
            // The dump is a sequence of SETTLED states: after every action the
            // engine advances its automatic phases until it needs a decision.
            game_setup::settle_single_player_state(&mut gs);
            dumper.record(if ok { "state" } else { "error" }, line, &gs);
        }
    }
}
