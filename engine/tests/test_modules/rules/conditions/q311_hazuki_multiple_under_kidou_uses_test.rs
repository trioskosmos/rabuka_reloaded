//! Q311 — 葉月恋 `PL!SP-pb2-005-R` ab#1 (常時).
//!
//! Printed text: 「このメンバーは、このメンバーの下に置かれている『Liella!』の
//! メンバーカードが持つ【起動】能力をすべて得る。」
//!
//! Q311 answers はい to 「同じ【起動】【ターン1回】を持つ同じメンバーカードが
//! 複数あるとき、その能力はその枚数分だけ使用できますか？」. Two DISTINCT
//! physical copies under Hazuki must therefore grant two separate uses of the
//! same once-per-turn 起動. The source card below is 鬼塚夏美
//! `PL!SP-bp5-020-N` (Liella!, 起動・ターン1回, 「E E：カードを1枚引く」),
//! whose draw is an observable per use and whose 2-energy cost is measurable.

use crate::helpers::*;

const HAZUKI: &str = "PL!SP-pb2-005-R";
/// Liella! member printing 起動・ターン1回「E E：カードを1枚引く」.
const NATSUMI: &str = "PL!SP-bp5-020-N";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Hazuki and push `n` DISTINCT physical copies of 鬼塚夏美 under her.
fn setup(game: &mut TestGame, n: usize) -> (i16, Vec<i16>) {
    let hazuki = game.id(HAZUKI);
    game.assert_card_identity(hazuki, HAZUKI);
    game.assert_card_in_group(hazuki, "Liella!", "Hazuki is a Liella! member");

    let mut sources = Vec::new();
    for _ in 0..n {
        sources.push(game.id(NATSUMI));
    }
    for &s in &sources {
        game.assert_card_identity(s, NATSUMI);
        game.assert_card_in_group(s, "Liella!", "the under-card must be Liella!");
    }
    // The whole point of Q311 is that these are two COPIES, not one card seen
    // twice. Pool ids differ; `new_id` aliases once the pool is exhausted.
    if n > 1 {
        assert_ne!(
            sources[0], sources[1],
            "Q311 fixture: two distinct physical copies are required"
        );
    }

    // Pin the premise that the source really prints a once-per-turn 起動.
    let src = game.db.get_card(sources[0]).unwrap();
    let kidou: Vec<_> = src
        .resolved_abilities()
        .filter(|a| a.triggers.as_ref().is_some_and(|t| t.contains("起動")))
        .collect();
    assert!(!kidou.is_empty(), "Q311 fixture: the source must print a 起動");
    assert!(
        kidou.iter().any(|a| a.use_limit == Some(1)),
        "Q311 fixture: the source's 起動 must be ターン1回"
    );

    game.state.player1.stage.stage[1] = hazuki;
    for &s in &sources {
        game.state.player1.stage.under_cards[1].push(s);
    }
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.give_energy(10);
    game.state.turn_number = 1;
    game.state.recalculate_constants();
    (hazuki, sources)
}

/// The 常時 must have registered one copied runtime ability PER under-card.
fn assert_copies_registered(game: &TestGame, hazuki: i16, sources: &[i16]) {
    let gained = game
        .state
        .gained_card_abilities
        .get(&hazuki)
        .unwrap_or_else(|| panic!("Hazuki did not gain any copied abilities"));
    assert_eq!(
        gained.len(),
        sources.len(),
        "one copied ability per distinct under-card"
    );
    assert!(
        gained
            .iter()
            .all(|a| a.triggers.as_ref().is_some_and(|t| t.contains("起動"))),
        "every copy must be the 起動 ability"
    );
    let origins = game
        .state
        .gained_ability_sources
        .get(&hazuki)
        .expect("gained ability sources must be recorded");
    for &s in sources {
        assert!(origins.contains(&s), "source {s} contributed a copy");
    }
}

fn hand_len(game: &TestGame) -> usize {
    game.state.player1.hand.cards.len()
}

/// Q311 — N=2: both distinct copies grant a use. Two activations, two draws,
/// four energy spent. This is the positive case the ruling asks for.
#[test]
fn q311_two_distinct_copies_grant_two_kidou_uses() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (hazuki, sources) = setup(&mut game, 2);
    assert_copies_registered(&game, hazuki, &sources);

    let h0 = hand_len(&game);
    let e0 = game.state.player1.energy_zone.active_count();

    let first = game.try_activate_ability(hazuki);
    assert!(first.is_ok(), "first copied 起動 must succeed: {first:?}");
    assert_eq!(hand_len(&game), h0 + 1, "first use draws exactly one card");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        e0 - 2,
        "first use pays the copied 2-energy cost"
    );

    let second = game.try_activate_ability(hazuki);
    assert!(
        second.is_ok(),
        "Q311: the SECOND distinct copy must grant a second use — got {second:?}"
    );
    assert_eq!(
        hand_len(&game),
        h0 + 2,
        "Q311: two copies => two once-per-turn uses => two draws"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        e0 - 4,
        "two uses pay 2 energy each"
    );
}

/// Q311 control — N=1: a single copy still obeys ターン1回, so the second
/// activation is refused and nothing changes. Without this, a test that
/// "get two uses" could pass on an engine that simply ignores the use limit.
#[test]
fn q311_single_copy_still_obeys_turn_once_limit() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (hazuki, sources) = setup(&mut game, 1);
    assert_copies_registered(&game, hazuki, &sources);

    let h0 = hand_len(&game);
    let e0 = game.state.player1.energy_zone.active_count();

    let first = game.try_activate_ability(hazuki);
    assert!(first.is_ok(), "first use of the single copy must succeed");
    assert_eq!(hand_len(&game), h0 + 1, "one draw from the one copy");
    assert_eq!(game.state.player1.energy_zone.active_count(), e0 - 2);

    let _second = game.try_activate_ability(hazuki);
    // The ruling does not pick HOW the engine enforces ターン1回 (refuse the
    // activation, or accept it and skip the effect). What must hold is the
    // observable: one copy yields exactly one use this turn.
    assert_eq!(
        hand_len(&game),
        h0 + 1,
        "one copy is ターン1回: a second use must not draw another card"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        e0 - 2,
        "a second use must not spend another 2 energy"
    );
    assert!(
        !game.has_pending_choice(),
        "a second use must not open a prompt: {}",
        game.pending_choice_summary()
    );
}
