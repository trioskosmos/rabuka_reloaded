//! 絢瀬絵里 `PL!-pb2-029-N` (登場 / ライブ開始時) — the ライブ開始時 arm.
//!
//! The existing file drives the 登場 arm with a real `play_to_stage`, but its
//! ライブ開始時 arm was only ever fired through `trigger_auto_ability`. Every
//! test here reaches live start through a real `set_live_card` + phase walk.
//!
//! @covers PL!-pb2-029 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const MAKI: &str = "PL!-pb2-029-N";
const MUS_ALLY: &str = "PL!-bp6-017-N"; // 小泉花陽, Printemps
const NON_MUS_ALLY: &str = "PL!S-bp5-012-N"; // 松浦果南, AZALEA
const IN_2: &str = "PL!-bp3-009-P"; // blade 2 — the printed bound
const OUT_3: &str = "PL!N-bp7-016-N"; // blade 3 — one over
const LIVE: &str = "PL!-sd1-019-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Walk to live start with Maki centre, `ally` (if any) in the left slot, and
/// the opponent's stage filled from `theirs`. Returns the game and their ids.
fn live_start_with(ally: Option<&str>, theirs: &[&str]) -> (TestGame, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    let maki = game.id(MAKI);
    game.assert_card_identity(maki, MAKI);
    game.assert_card_in_group(maki, "μ's", "Maki must be μ's");
    let ally_id = ally.map(|c| {
        let id = game.id(c);
        if c != NON_MUS_ALLY {
            game.assert_card_in_group(id, "μ's", "the ally must be μ's");
        } else {
            assert!(
                !rabuka_engine::ability::util::card_matches_group_str(
                    &game.db,
                    id,
                    Some("μ's"),
                ),
                "the negative case needs a non-μ's ally"
            );
        }
        id
    });
    game.state.player1.stage.stage = [ally_id.unwrap_or(-1), maki, -1];
    let ids: Vec<i16> = theirs.iter().map(|c| game.new_id(c)).collect();
    for (i, &id) in ids.iter().enumerate() {
        game.state.player2.stage.stage[i] = id;
    }

    let live = game.id(LIVE);
    game.state.player1.hand.cards.push(live);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.pass();
    game.pass();
    game.drain_auto_ability_choices();
    (game, ids)
}

fn is_waited(game: &TestGame, ids: &[i16]) -> Vec<bool> {
    ids.iter()
        .map(|&id| game.state.mods.get_orientation_modifier(id) == Some("wait"))
        .collect()
}

/// Pin the printed blade counts: the whole boundary claim rests on 2 vs 3.
#[test]
fn fixture_blade_counts_are_the_boundary() {
    let game = TestGame::new(load_real_database());
    assert_eq!(game.db.get_card(game.id(IN_2)).map(|c| c.blade), Some(2));
    assert_eq!(game.db.get_card(game.id(OUT_3)).map(|c| c.blade), Some(3));
}

#[test]
fn live_start_waits_low_blade_opponent_member() {
    let (game, ids) = live_start_with(Some(MUS_ALLY), &[IN_2]);
    assert_eq!(
        is_waited(&game, &ids),
        vec![true],
        "元々持つブレード2つ以下 is waited at the live-start arm"
    );
}

#[test]
fn live_start_boundary_excludes_three_blade_member() {
    let (game, ids) = live_start_with(Some(MUS_ALLY), &[OUT_3, IN_2]);
    assert_eq!(
        is_waited(&game, &ids),
        vec![false, true],
        "3-blade opponent is out; 2-blade is in — the ≤2 bound is exact"
    );
}

#[test]
fn live_start_with_non_mus_ally_waits_nobody() {
    let (game, ids) = live_start_with(Some(NON_MUS_ALLY), &[IN_2]);
    assert_eq!(
        is_waited(&game, &ids),
        vec![false],
        "『μ's』のみ is false with an AZALEA ally, so the eligible target is untouched"
    );
}

/// The same printed ability's 登場 arm, driven directly from a test body (the
/// older fixture calls `play_to_stage` only through two helper levels).
#[test]
fn debut_from_hand_waits_low_blade_opponent_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let maki = game.id(MAKI);
    let low = game.new_id(IN_2);
    game.state.player2.stage.stage = [low, -1, -1];
    game.state.player1.hand.cards.push(maki);
    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);
    game.play_to_stage(maki, MemberArea::Center);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "the 登場 arm of the same dual-trigger ability waits the low-blade target"
    );
}
