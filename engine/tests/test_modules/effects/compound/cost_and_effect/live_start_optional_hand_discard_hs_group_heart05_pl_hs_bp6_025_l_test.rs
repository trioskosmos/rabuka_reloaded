//! `PL!HS-bp6-025-L` ツバサ・ラ・リベルテ ab#0 (ライブ開始時):
//!
//!   手札を1枚控え室に置いてもよい：ライブ終了時まで、自分のステージにいる
//!   『蓮ノ空』のメンバー1人は、heart05 を得る。
//!
//! The baseline listed idx 794 as covered-but-undriven: the card appeared in
//! waitroom/live fixtures, but nothing ever walked the live-start window that
//! hands this ability to the resolver. All tests below set this live card and
//! walk through the real live-set phases.
//!
//! Load-bearing clauses pinned here:
//!   * 「手札を1枚」 is an OPTIONAL cost — declining keeps the card in hand and
//!     grants nothing;
//!   * 『蓮ノ空』 filters the stage targets — a μ's member is not offered and
//!     never gains heart05;
//!   * 「メンバー1人」 — exactly one of two eligible members is buffed;
//!   * 「ライブ終了時まで」 — the grant is gone once the live closes.
//!
//! @covers PL!HS-bp6-025 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const WING: &str = "PL!HS-bp6-025-L";
const HS_A: &str = "PL!HS-sd1-012-SD"; // 百生吟子, 蓮ノ空, no ability
const HS_B: &str = "PL!HS-sd1-011-SD"; // 大沢瑠璃乃, 蓮ノ空, no ability
const MUS: &str = "PL!-sd1-010-SD"; // μ's filler, no ability
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    hs_a: i16,
    hs_b: i16,
    mus: i16,
    cost: i16,
}

/// Stage three members, set Wing as the live card, and walk to the live-start
/// window. The hand is pinned to exactly `cost` + the live so the optional
/// discard has one unambiguous candidate.
fn walk_live_start(stage: [Option<&str>; 3]) -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let mut ids = [ -1i16; 3 ];
    for (slot, card_no) in stage.iter().enumerate() {
        if let Some(no) = card_no {
            let id = game.new_id(no);
            game.assert_card_identity(id, no);
            if no.starts_with("PL!HS") {
                game.assert_card_in_group(id, "蓮ノ空", "fixture: this must be a 蓮ノ空 member");
            } else {
                game.assert_card_in_group(id, "μ's", "fixture: the control must be a μ's member");
            }
            ids[slot] = id;
        }
    }
    game.state.player1.stage.stage = ids;

    let live = game.id(WING);
    game.assert_card_identity(live, WING);
    let cost = game.new_id(FILLER);

    for _ in 0..5 {
        game.pass();
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(cost);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.pass();
    game.pass();

    Fixture {
        game,
        hs_a: ids[0],
        hs_b: ids[2],
        mus: ids[1],
        cost,
    }
}

fn heart05(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart05)
}

/// Pay the optional cost and pick the second eligible member. The stage choice
/// must be filtered to 蓮ノ空 members only.
#[test]
fn paying_grants_heart05_to_one_selected_hasunosora_member() {
    let mut f = walk_live_start([Some(HS_A), Some(MUS), Some(HS_B)]);

    assert!(
        f.game.has_pending_choice(),
        "the live's own ライブ開始時 must raise the optional discard. Got:\n{}",
        f.game.pending_choice_summary()
    );
    match f.game.get_pending_choice() {
        Choice::SelectCard { zone, count, allow_skip, .. } => {
            assert_eq!(zone, "hand", "the optional cost is one card from the hand");
            assert_eq!(*count, 1);
            assert!(*allow_skip, "手札を1枚控え室に置いてもよい is optional");
        }
        other => panic!("expected the optional hand discard, got {other:?}"),
    }
    f.game.select_indices(&[0]); // pay with the single hand card

    assert!(
        f.game.has_pending_choice(),
        "paying must open the 『蓮ノ空』 member selection. Got:\n{}",
        f.game.pending_choice_summary()
    );
    match f.game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            filtered_indices: Some(indices),
            target_player_id,
            ..
        } => {
            assert_eq!(zone, "stage");
            assert_eq!(indices, &[0, 2], "only the two 蓮ノ空 members are eligible");
            assert_eq!(target_player_id.as_deref(), Some("self"));
        }
        other => panic!("expected a filtered stage choice, got {other:?}"),
    }
    f.game.select_indices(&[1]); // the second filtered candidate = HS_B

    assert!(
        f.game.state.player1.waitroom.cards.contains(&f.cost),
        "the paid hand card reached the waitroom"
    );
    assert_eq!(heart05(&f.game, f.hs_b), 1, "selected member gains heart05");
    assert_eq!(heart05(&f.game, f.hs_a), 0, "members are chosen individually");
    assert_eq!(heart05(&f.game, f.mus), 0, "μ's member is not a 蓮ノ空 member");
    assert!(
        !f.game.has_pending_choice(),
        "the chain resolved completely. Got:\n{}",
        f.game.pending_choice_summary()
    );
}

/// Declining the optional cost leaves the hand intact and grants no heart.
#[test]
fn declining_the_optional_discard_grants_nothing() {
    let mut f = walk_live_start([Some(HS_A), Some(MUS), Some(HS_B)]);

    assert!(f.game.has_pending_choice(), "precondition: the pay/skip prompt");
    match f.game.get_pending_choice() {
        Choice::SelectCard { allow_skip, .. } => assert!(*allow_skip),
        other => panic!("expected a skippable hand choice, got {other:?}"),
    }
    f.game
        .try_select_indices(&[])
        .expect("declining the optional cost must be accepted");

    assert!(
        f.game.state.player1.hand.cards.contains(&f.cost),
        "skipped cost: the hand card stays"
    );
    assert!(
        !f.game.state.player1.waitroom.cards.contains(&f.cost),
        "skipped cost: nothing was discarded"
    );
    assert_eq!(heart05(&f.game, f.hs_a), 0);
    assert_eq!(heart05(&f.game, f.hs_b), 0);
    assert_eq!(heart05(&f.game, f.mus), 0);
    assert!(
        !f.game.has_pending_choice(),
        "skipping ends the chain. Got:\n{}",
        f.game.pending_choice_summary()
    );
}

/// With no 蓮ノ空 member on stage there is nothing to grant the heart to.
#[test]
fn no_hasunosora_member_on_stage_grants_no_heart() {
    let mut f = walk_live_start([Some(MUS), None, Some(MUS)]);

    assert!(f.game.has_pending_choice(), "precondition: the optional cost");
    f.game.select_indices(&[0]);
    assert!(
        f.game.state.player1.waitroom.cards.contains(&f.cost),
        "precondition: the optional cost really was paid in this branch"
    );
    // The heart grant has no target — the effect must not invent one.
    assert_eq!(heart05(&f.game, f.mus), 0, "the μ's member never gains heart05");
    assert!(
        !f.game.has_pending_choice(),
        "no dangling selection. Got:\n{}",
        f.game.pending_choice_summary()
    );
}

/// 「ライブ終了時まで」: the grant is temporary, not a permanent member buff.
#[test]
fn granted_heart05_expires_when_the_live_ends() {
    let mut f = walk_live_start([Some(HS_A), Some(MUS), Some(HS_B)]);
    f.game.select_indices(&[0]); // pay
    assert!(f.game.has_pending_choice());
    f.game.select_indices(&[1]); // HS_B
    assert_eq!(heart05(&f.game, f.hs_b), 1, "precondition: the grant is active");

    f.game.advance_to_phase(Phase::LiveVictoryDetermination);
    let drained = f.game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    f.game.advance_to_phase(Phase::Active);
    let drained = f.game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        heart05(&f.game, f.hs_b),
        0,
        "ライブ終了時まで — the temporary heart05 is gone after the live"
    );
}
