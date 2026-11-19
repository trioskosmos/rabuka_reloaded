//! Interactive human-vs-v7 harness.
//!
//! One process, one stdin loop. It prints the board and the legal actions, you
//! type a number, it executes the action and prints the next decision.
//!
//! Commands:
//!   number       play that option
//!   u / undo     step back one of my decisions
//!   r / redo     replay the decision I undid
//!   g N / goto N jump to visited decision N
//!   a / auto     let the current auto-bot choose
//!   v7 / v8 / v10  one-shot named-bot choice
//!   p / print    redraw the current decision
//!   q / quit     stop
//!   ? / help     list commands
//!
//! Usage:
//!   human_vs_v7 --seed 11 --deck "5CP3Z idou" --side p1
//!   human_vs_v7 --seed 11 --deck "5CP3Z idou" --side p1 --auto --bot v10
//!
//! Flags:
//!   --seed N       deal seed (default 11)
//!   --deck NAME    deck name under web_ui/decks (default "5CP3Z idou")
//!   --side p1|p2   which seat I play (default p1)
//!   --bot NAME     auto-bot: v7, v8, v10 (default v8)
//!   --auto         play my seat with the auto-bot instead of stdin
//!   --quiet        suppress the opponent's per-action lines

use rabuka_engine::bin_common::{execute_and_settle, fresh_database, load_deck};
use rabuka_engine::bot::{
    choose_live_set_v7, choose_live_set_v8, choose_mulligan_v7, choose_mulligan_v8, strategy_v7,
    strategy_v8, v10_live_solver,
};
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_setup::{self, Action};
use rabuka_engine::game_state::{GameResult, GameState};
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::types::Phase;
use std::io::{self, BufRead, Write};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bot {
    V7,
    V8,
    V10,
}

impl Bot {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "v7" | "v7plain" => Some(Self::V7),
            "v8" => Some(Self::V8),
            "v10" => Some(Self::V10),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Play(usize),
    Undo,
    Redo,
    Goto(usize),
    Auto,
    Bot(Bot),
    Print,
    Quit,
    Help,
    Empty,
    Unknown(String),
}

impl Command {
    pub fn parse(line: &str) -> Self {
        let s = line.trim();
        if s.is_empty() {
            return Self::Empty;
        }
        if let Some(rest) = s
            .strip_prefix("g ")
            .or_else(|| s.strip_prefix("goto "))
        {
            return match rest.trim().parse::<usize>() {
                Ok(n) => Self::Goto(n),
                Err(_) => Self::Unknown(s.to_string()),
            };
        }
        match s.to_ascii_lowercase().as_str() {
            "u" | "undo" => Self::Undo,
            "r" | "redo" => Self::Redo,
            "a" | "auto" => Self::Auto,
            "p" | "print" => Self::Print,
            "q" | "quit" | "exit" => Self::Quit,
            "?" | "h" | "help" => Self::Help,
            "v7" => Self::Bot(Bot::V7),
            "v8" => Self::Bot(Bot::V8),
            "v10" => Self::Bot(Bot::V10),
            _ => match s.parse::<usize>() {
                Ok(n) => Self::Play(n),
                Err(_) => Self::Unknown(s.to_string()),
            },
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut seed = 11u32;
    let mut deck = "5CP3Z idou".to_string();
    let mut side = "p1".to_string();
    let mut auto_bot = Bot::V8;
    let mut auto = false;
    let mut quiet = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                seed = args[i].parse().expect("--seed needs a number");
            }
            "--deck" => {
                i += 1;
                deck = args[i].clone();
            }
            "--side" => {
                i += 1;
                side = args[i].clone();
            }
            "--bot" => {
                i += 1;
                auto_bot = Bot::parse(&args[i]).expect("--bot must be v7, v8, or v10");
            }
            "--auto" => auto = true,
            "--quiet" => quiet = true,
            "--help" | "-h" => {
                print_usage();
                return;
            }
            other => panic!("unknown flag {other}"),
        }
        i += 1;
    }

    rabuka_engine::core::runtime_flags::set_action_display(false);
    rabuka_engine::core::runtime_flags::set_logging_enabled(false);

    let mut db: Arc<CardDatabase> = fresh_database();
    let nums = load_deck(&deck);
    let (t1, t2) = game_setup::build_two_decks(&mut db, &nums, &nums).expect("decks");
    let my_me: u8 = if side == "p1" { 0 } else { 1 };

    rabuka_engine::rng::seed(seed);
    let gs = deal(&db, &t1, &t2);

    if auto {
        run_auto(gs, &db, my_me, quiet, auto_bot);
    } else {
        run_interactive(gs, &db, my_me, quiet, auto_bot);
    }
}

fn print_usage() {
    println!(
        "human_vs_v7 --seed 11 --deck \"5CP3Z idou\" --side p1\n\
         flags: --seed N --deck NAME --side p1|p2 --bot v7|v8|v10 --auto --quiet"
    );
}

fn deal(
    db: &Arc<CardDatabase>,
    t1: &rabuka_engine::deck_builder::Deck,
    t2: &rabuka_engine::deck_builder::Deck,
) -> GameState {
    let mut d1 = t1.clone();
    let mut d2 = t2.clone();
    d1.shuffle_main_deck();
    d1.shuffle_energy_deck();
    d2.shuffle_main_deck();
    d2.shuffle_energy_deck();
    let mut p1 = rabuka_engine::player::Player::new("p1".into(), "P1".into(), true);
    let mut p2 = rabuka_engine::player::Player::new("p2".into(), "P2".into(), false);
    p1.set_main_deck(d1.main_deck);
    p1.set_energy_deck(d1.energy_deck);
    p2.set_main_deck(d2.main_deck);
    p2.set_energy_deck(d2.energy_deck);
    let mut gs = GameState::new(p1, p2, Arc::clone(db));
    game_setup::setup_game(&mut gs);
    gs
}

fn choose(bot: Bot, gs: &GameState, actions: &[Action], me: u8, db: &CardDatabase) -> Action {
    match gs.current_phase {
        Phase::RockPaperScissors => cycle_rps(actions),
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => match bot {
            Bot::V7 => choose_mulligan_v7(gs, actions, db),
            Bot::V8 | Bot::V10 => choose_mulligan_v8(gs, actions, db),
        },
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => match bot {
            Bot::V7 => choose_live_set_v7(gs, actions, db),
            Bot::V8 => choose_live_set_v8(gs, actions, db),
            Bot::V10 => v10_live_solver::choose_live_set(gs, actions, db),
        },
        _ => match bot {
            Bot::V7 => strategy_v7::choose_action_v7(gs, actions, me),
            Bot::V8 | Bot::V10 => strategy_v8::choose_action(gs, actions, me),
        },
    }
}

fn cycle_rps(actions: &[Action]) -> Action {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RPS: AtomicUsize = AtomicUsize::new(0);
    let cycle = [
        game_setup::ActionType::RockChoice,
        game_setup::ActionType::PaperChoice,
        game_setup::ActionType::ScissorsChoice,
    ];
    let i = RPS.fetch_add(1, Ordering::Relaxed) % cycle.len();
    actions
        .iter()
        .find(|a| a.action_type == cycle[i])
        .or_else(|| actions.first())
        .cloned()
        .unwrap_or_else(|| unreachable!("RPS offers at least one gesture"))
}

fn index_of(actions: &[Action], action: &Action) -> usize {
    actions
        .iter()
        .position(|a| signature(a) == signature(action))
        .unwrap_or(0)
}

fn advance_to_my_decision(
    gs: &mut GameState,
    db: &CardDatabase,
    my_me: u8,
    quiet: bool,
) -> Option<Vec<Action>> {
    for _ in 0..4000 {
        TurnEngine::check_victory_condition(gs);
        if gs.game_result != GameResult::Ongoing {
            return None;
        }
        if game_setup::auto_advance_one(gs) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(gs);
        if actions.is_empty() {
            TurnEngine::advance_phase(gs);
            continue;
        }
        let active_me = if gs.active_player().id == "p1" { 0u8 } else { 1u8 };
        if active_me != my_me {
            let action = choose(Bot::V7, gs, &actions, 1 - my_me, db);
            if !quiet {
                println!("  v7 plays {}", describe(&action, db));
            }
            let _ = execute_and_settle(gs, &action);
            continue;
        }
        return Some(actions);
    }
    None
}

struct Frame {
    gs: GameState,
    decision: usize,
    log_len: usize,
    action: Option<Action>,
}

fn run_interactive(
    mut gs: GameState,
    db: &Arc<CardDatabase>,
    my_me: u8,
    quiet: bool,
    auto_bot: Bot,
) {
    let mut timeline: Vec<Frame> = Vec::new();
    let mut cursor = 0usize;
    let mut log: Vec<String> = Vec::new();
    let stdin = io::stdin();

    loop {
        let Some(actions) = advance_to_my_decision(&mut gs, db, my_me, quiet) else {
            report(&gs, my_me, &log);
            return;
        };

        let decision = if cursor < timeline.len() {
            timeline[cursor].decision
        } else {
            timeline.last().map_or(1, |f| f.decision + 1)
        };
        publish_hand(if my_me == 0 {
            &gs.player1.hand.cards
        } else {
            &gs.player2.hand.cards
        });
        print_decision(&gs, db, my_me, &actions, decision);

        print!("\n> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }

        let chosen = match Command::parse(&line) {
            Command::Play(idx) => actions[idx.min(actions.len() - 1)].clone(),
            Command::Auto => {
                let a = choose(auto_bot, &gs, &actions, my_me, db);
                actions[index_of(&actions, &a)].clone()
            }
            Command::Bot(bot) => {
                let a = choose(bot, &gs, &actions, my_me, db);
                actions[index_of(&actions, &a)].clone()
            }
            Command::Undo => {
                if cursor == 0 {
                    println!("  already at the first decision");
                    continue;
                }
                cursor -= 1;
                gs = timeline[cursor].gs.clone();
                log.truncate(timeline[cursor].log_len);
                println!("  undo -> decision {}", timeline[cursor].decision);
                continue;
            }
            Command::Redo => {
                if cursor >= timeline.len() {
                    println!("  nothing to redo");
                    continue;
                }
                let Some(action) = timeline[cursor].action.clone() else {
                    println!("  nothing to redo");
                    continue;
                };
                gs = timeline[cursor].gs.clone();
                let d = timeline[cursor].decision;
                log.truncate(timeline[cursor].log_len);
                let line = format!("D{d} {}", describe(&action, db));
                println!("  >> {line}");
                log.push(line);
                let _ = execute_and_settle(&mut gs, &action);
                cursor += 1;
                continue;
            }
            Command::Goto(target) => {
                if let Some(idx) = timeline.iter().position(|f| f.decision == target) {
                    cursor = idx;
                    gs = timeline[idx].gs.clone();
                    log.truncate(timeline[idx].log_len);
                    println!("  goto -> decision {target}");
                } else {
                    let visited: Vec<String> =
                        timeline.iter().map(|f| f.decision.to_string()).collect();
                    println!(
                        "  decision {target} is not in this line; visited: {}",
                        visited.join(", ")
                    );
                }
                continue;
            }
            Command::Print => continue,
            Command::Help => {
                println!(
                    "  number       play that option\n  \
                     u / undo     step back one decision\n  \
                     r / redo     replay the undone decision\n  \
                     g N / goto N jump to visited decision N\n  \
                     a / auto     current auto-bot chooses\n  \
                     v7 / v8 / v10 one-shot named bot\n  \
                     p / print    redraw\n  \
                     q / quit     stop"
                );
                continue;
            }
            Command::Quit => return,
            Command::Empty => continue,
            Command::Unknown(cmd) => {
                println!("  unknown command {cmd:?}; use ? for help");
                continue;
            }
        };

        if cursor < timeline.len() {
            timeline[cursor].gs = gs.clone();
            timeline[cursor].decision = decision;
            timeline[cursor].log_len = log.len();
            timeline[cursor].action = Some(chosen.clone());
            timeline.truncate(cursor + 1);
        } else {
            timeline.push(Frame {
                gs: gs.clone(),
                decision,
                log_len: log.len(),
                action: Some(chosen.clone()),
            });
        }
        let line = format!("D{decision} {}", describe(&chosen, db));
        println!("  >> {line}");
        log.push(line);
        let _ = execute_and_settle(&mut gs, &chosen);
        cursor += 1;
    }
}

fn run_auto(mut gs: GameState, db: &Arc<CardDatabase>, my_me: u8, quiet: bool, bot: Bot) {
    let mut log: Vec<String> = Vec::new();
    for _ in 0..4000 {
        let Some(actions) = advance_to_my_decision(&mut gs, db, my_me, quiet) else {
            break;
        };
        publish_hand(if my_me == 0 {
            &gs.player1.hand.cards
        } else {
            &gs.player2.hand.cards
        });
        let action = choose(bot, &gs, &actions, my_me, db);
        let line = format!("D{} {}", log.len() + 1, describe(&action, db));
        println!("  >> {line}");
        log.push(line);
        let _ = execute_and_settle(&mut gs, &action);
    }
    report(&gs, my_me, &log);
}

fn print_decision(gs: &GameState, db: &CardDatabase, my_me: u8, actions: &[Action], decision: usize) {
    println!("\n############ DECISION {decision} ############");
    render(gs, db, my_me);
    println!("\nOPTIONS:");
    for (i, action) in actions.iter().enumerate() {
        println!("  [{i:>2}] {}", describe(action, db));
    }

    if gs.current_phase != Phase::RockPaperScissors {
        let a = choose(Bot::V8, gs, actions, my_me, db);
        println!(
            "\n  v8 would play [{}]: {}",
            index_of(actions, &a),
            describe(&a, db)
        );
    }
    if matches!(
        gs.current_phase,
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
    ) {
        let a = choose(Bot::V10, gs, actions, my_me, db);
        println!(
            "  v10 would play [{}]: {}",
            index_of(actions, &a),
            describe(&a, db)
        );
        print_live_model(gs, db, my_me);
    }
    println!("\n  commands: number | u | r | g N | a | v7/v8/v10 | p | q | ?");
}

fn print_live_model(gs: &GameState, db: &CardDatabase, my_me: u8) {
    if std::env::var_os("V8_MODEL").is_none() {
        return;
    }
    let Some(pred) = strategy_v8::predict_live_set_v8(gs, db) else {
        return;
    };
    println!(
        "  v8 model: board {} hearts, need {}, P(ours) {:.3}, P(theirs) {:.3}, \
         P(we place) {:.3}, P(they place) {:.3}",
        pred.board_hearts,
        pred.need_hearts,
        pred.p_pass,
        pred.opp_pass,
        pred.p_place,
        pred.opp_place
    );
    println!(
        "            lives {:?}, junk {:?}, {} priceable life(s), board blades {}",
        pred.lives,
        pred.junk,
        pred.n_lives_in_hand,
        board_blades(gs, my_me)
    );
}

fn board_blades(gs: &GameState, me: u8) -> i32 {
    gs.seat_player(me)
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| gs.card_database.get_card(c).map(|k| i32::from(k.blade)))
        .sum()
}

fn render(gs: &GameState, db: &CardDatabase, me: u8) {
    let (mine, theirs) = if me == 0 {
        (&gs.player1, &gs.player2)
    } else {
        (&gs.player2, &gs.player1)
    };
    println!(
        "\n  TURN {}  PHASE {:?}  {}",
        gs.turn_number,
        gs.current_phase,
        if gs.active_player().id == mine.id {
            "I am ACTIVE"
        } else {
            "I am waiting"
        }
    );
    println!(
        "  ME  success {}/3  energy {}",
        mine.success_live_card_zone.cards.len(),
        mine.energy_zone.active_count()
    );
    println!(
        "  OPP success {}/3  (hand hidden)",
        theirs.success_live_card_zone.cards.len()
    );
    for (label, p) in [("ME ", mine), ("OPP", theirs)] {
        let stage: Vec<String> = p
            .stage
            .stage
            .iter()
            .map(|&id| {
                if id < 0 {
                    "[empty]".to_string()
                } else {
                    let card = db.get_card(id);
                    let cost = card.and_then(|c| c.cost).unwrap_or(0);
                    let blade = card.map_or(0, |c| c.blade);
                    let wait = gs.mods.get_orientation_modifier(id) == Some("wait");
                    let hearts = hearts_of(db, id);
                    format!(
                        "{}[c{cost} b{blade}{}{}]",
                        short(db, id),
                        if wait { " WAIT" } else { "" },
                        if hearts.is_empty() {
                            String::new()
                        } else {
                            format!(" h:{hearts}")
                        }
                    )
                }
            })
            .collect();
        println!("  {label} stage: {}", stage.join(" | "));
    }
    let hand: Vec<String> = mine
        .hand
        .cards
        .iter()
        .map(|&id| {
            let card = db.get_card(id);
            let cost = card.and_then(|c| c.cost).unwrap_or(0);
            let blade = card.map_or(0, |c| c.blade);
            let hearts = hearts_of(db, id);
            let need = need_of(db, id);
            if need.is_empty() {
                format!(
                    "{}[c{cost} b{blade}{}]",
                    short(db, id),
                    if hearts.is_empty() {
                        String::new()
                    } else {
                        format!(" h:{hearts}")
                    }
                )
            } else {
                format!(
                    "*{}[s{} n:{need}]",
                    short(db, id),
                    card.and_then(|c| c.score).unwrap_or(0)
                )
            }
        })
        .collect();
    println!("  ME  hand: {}", hand.join("  "));
    let live: Vec<String> = mine
        .live_card_zone
        .cards
        .iter()
        .map(|&id| format!("{} n:{}", short(db, id), need_of(db, id)))
        .collect();
    if !live.is_empty() {
        println!("  ME  live zone: {}", live.join(" | "));
    }
}

fn report(gs: &GameState, me: u8, log: &[String]) {
    let (mine, theirs) = if me == 0 {
        (&gs.player1, &gs.player2)
    } else {
        (&gs.player2, &gs.player1)
    };
    let a = mine.success_live_card_zone.cards.len();
    let b = theirs.success_live_card_zone.cards.len();
    println!("\n================ RESULT ================");
    println!(
        "  {:?}   ME {a} - OPP {b}   turns {}",
        gs.game_result, gs.turn_number
    );
    if a >= 3 && b <= 2 {
        println!("  >>> I WON");
    } else if b >= 3 && a <= 2 {
        println!("  >>> I LOST");
    }
    println!("  my decisions: {}", log.len());
}

fn signature(a: &Action) -> String {
    let p = a.parameters.as_ref();
    format!(
        "{:?}|id={:?}|idx={:?}|area={:?}|baton={:?}|abilities={:?}",
        a.action_type,
        p.and_then(|p| p.card_id),
        p.and_then(|p| p.card_index),
        p.and_then(|p| p.stage_area_index),
        p.and_then(|p| p.use_baton_touch),
        p.and_then(|p| p.ability_index),
    )
}

fn short(db: &CardDatabase, id: i16) -> String {
    match db.get_card(id) {
        None => format!("#{id}"),
        Some(c) => c.name.chars().take(10).collect(),
    }
}

fn describe(a: &Action, db: &CardDatabase) -> String {
    let p = a.parameters.as_ref();
    let hand_idx = p.and_then(|p| p.card_index);
    let card = p
        .and_then(|p| p.card_id)
        .map(|c| short(db, c))
        .or_else(|| {
            hand_idx
                .and_then(|i| {
                    CURRENT_HAND
                        .get()
                        .and_then(|h| h.lock().ok())
                        .and_then(|h| h.get(i).copied())
                })
                .map(|c| short(db, c))
        });
    let card_or_hand = card.unwrap_or_else(|| match hand_idx {
        Some(i) => format!("hand#{i}"),
        None => String::new(),
    });
    match a.action_type {
        game_setup::ActionType::PlayMemberToStage => format!(
            "PlayMember {card_or_hand} area={:?} baton={:?}",
            p.and_then(|p| p.stage_area.clone()),
            p.and_then(|p| p.use_baton_touch)
        ),
        game_setup::ActionType::SelectLiveCard => format!("SelectLive {card_or_hand}"),
        game_setup::ActionType::ConfirmLiveCardSet => format!(
            "ConfirmLiveSet {:?}",
            p.and_then(|p| p.card_indices.clone()).unwrap_or_default()
        ),
        game_setup::ActionType::Pass => "Pass".to_string(),
        other => {
            if card_or_hand.is_empty() {
                format!("{other:?}")
            } else {
                format!("{other:?} {card_or_hand}")
            }
        }
    }
}

static CURRENT_HAND: std::sync::OnceLock<std::sync::Mutex<Vec<i16>>> = std::sync::OnceLock::new();

fn publish_hand(hand: &[i16]) {
    let cell = CURRENT_HAND.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    if let Ok(mut h) = cell.lock() {
        *h = hand.to_vec();
    }
}

fn hearts_of(db: &CardDatabase, id: i16) -> String {
    db.get_card(id)
        .and_then(|c| c.base_heart.as_ref())
        .map(|h| {
            h.hearts
                .iter()
                .map(|(k, v)| format!("{:?}{v}", k.to_string().chars().last().unwrap_or('?')))
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

fn need_of(db: &CardDatabase, id: i16) -> String {
    db.get_card(id)
        .and_then(|c| c.need_heart.as_ref())
        .map(|h| {
            h.hearts
                .iter()
                .map(|(k, v)| format!("{:?}{v}", k.to_string().chars().last().unwrap_or('?')))
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}
