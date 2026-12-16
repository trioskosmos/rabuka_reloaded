//! X10 pin: the single name↔kind table must round-trip every CLI
//! name exactly, and `ALL` (help text / validation) must agree with
//! it — the pre-X10 shape had three hand-synced copies (`ALL`,
//! `parse`, `name`) that could drift independently.

use rabuka_engine::bot::registry::BotKind;

#[test]
fn botkind_name_table_round_trips_every_cli_name() {
    for &cli in BotKind::ALL {
        let kind = BotKind::parse(cli);
        assert_eq!(kind.name(), cli, "name(parse({cli:?})) must round-trip");
        assert_eq!(BotKind::parse(kind.name()), kind);
    }
    // No duplicate CLI names (a dup would make parse/name disagree
    // on which row wins).
    let mut sorted: Vec<&str> = BotKind::ALL.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), BotKind::ALL.len(), "duplicate CLI names in ALL");
}

#[test]
fn botkind_parse_keeps_random_catch_all() {
    // Historical semantics: arena entry points validate against ALL
    // first; in-process parse of an unknown name falls back to Random.
    assert_eq!(BotKind::parse("random"), BotKind::Random);
    assert_eq!(BotKind::parse("no-such-bot"), BotKind::Random);
    assert_eq!(BotKind::parse(""), BotKind::Random);
}
