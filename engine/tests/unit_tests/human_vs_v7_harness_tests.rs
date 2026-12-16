//! The harness is a bin, not a lib target. Including its source here makes the
//! full `run_all` target compile it, and the tests pin the command parser.

#[path = "../../src/bin/human_vs_v7.rs"]
#[allow(dead_code)]
mod human_vs_v7_bin;

use human_vs_v7_bin::{Bot, Command};

#[test]
fn command_parser_covers_the_interactive_commands() {
    assert_eq!(Command::parse(""), Command::Empty);
    assert_eq!(Command::parse(" 7 "), Command::Play(7));
    assert_eq!(Command::parse("u"), Command::Undo);
    assert_eq!(Command::parse("undo"), Command::Undo);
    assert_eq!(Command::parse("r"), Command::Redo);
    assert_eq!(Command::parse("g 12"), Command::Goto(12));
    assert_eq!(Command::parse("goto 3"), Command::Goto(3));
    assert_eq!(Command::parse("a"), Command::Auto);
    assert_eq!(Command::parse("auto"), Command::Auto);
    // B2: the v10 seat is deleted; pin the rejection.
    assert_eq!(Command::parse("v10"), Command::Unknown("v10".to_string()));
    assert_eq!(Command::parse("p"), Command::Print);
    assert_eq!(Command::parse("q"), Command::Quit);
    assert_eq!(Command::parse("?"), Command::Help);
}

#[test]
fn command_parser_rejects_bad_jumps_and_unknown_words() {
    assert_eq!(
        Command::parse("g nope"),
        Command::Unknown("g nope".to_string())
    );
    assert_eq!(
        Command::parse("wat"),
        Command::Unknown("wat".to_string())
    );
}

#[test]
fn bot_names_are_stable() {
    assert_eq!(Bot::parse("v7"), Some(Bot::V7));
    assert_eq!(Bot::parse("v7plain"), Some(Bot::V7));
    assert_eq!(Bot::parse("v8"), Some(Bot::V8));
    assert_eq!(Bot::parse("v10"), None);
    assert_eq!(Bot::parse("nonsense"), None);
}
