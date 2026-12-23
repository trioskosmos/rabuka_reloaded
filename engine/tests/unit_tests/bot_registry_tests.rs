//! X10 pin: the single name↔kind table must round-trip every CLI
//! name exactly, and `ALL` (help text / validation) must agree with
//! it — the pre-X10 shape had three hand-synced copies (`ALL`,
//! `parse`, `name`) that could drift independently.

use rabuka_engine::bot::registry::{weighted_kind_pick, BotKind};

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

#[test]
fn weighted_kind_pick_is_deterministic_and_respects_weights() {
    // Zero weight is never selected, whatever the index.
    let only_v15 = [(BotKind::V7, 0.0), (BotKind::V15, 1.0)];
    for game in 1..=200 {
        assert_eq!(
            weighted_kind_pick(&only_v15, game, 11, false),
            Some(BotKind::V15)
        );
    }
    // Nothing usable -> None (the arena falls back to its declared p2).
    assert_eq!(weighted_kind_pick(&[], 1, 11, false), None);
    assert_eq!(
        weighted_kind_pick(&[(BotKind::V8, 0.0), (BotKind::V15, -1.0)], 1, 11, false),
        None
    );
    // Deterministic: same inputs, same pick; the seat is part of the key.
    let both = [(BotKind::V8, 1.0), (BotKind::V15, 1.0)];
    assert_eq!(
        weighted_kind_pick(&both, 7, 11, false),
        weighted_kind_pick(&both, 7, 11, false)
    );
    // Weights are honoured in aggregate (5000 draws, 50/50).
    let mut v8 = 0;
    for game in 1..=5_000 {
        match weighted_kind_pick(&both, game, 11, false) {
            Some(BotKind::V8) => v8 += 1,
            Some(BotKind::V15) => {}
            other => panic!("unexpected pick {other:?}"),
        }
    }
    let share = v8 as f64 / 5_000.0;
    assert!(
        (share - 0.5).abs() < 0.05,
        "v8 share {share} should be near 0.5"
    );
    // A 3:1 mix is roughly 75/25.
    let mix = [(BotKind::V8, 3.0), (BotKind::V15, 1.0)];
    let v8 = (1..=5_000)
        .filter(|&g| weighted_kind_pick(&mix, g, 11, false) == Some(BotKind::V8))
        .count();
    let share = v8 as f64 / 5_000.0;
    assert!((share - 0.75).abs() < 0.05, "v8 share {share} should be near 0.75");
}
