//! 天王寺璃奈 `PL!N-PR-026-PR` ab#0 (登場, idx 897):
//! 自分の控え室からコスト9以下の『虹ヶ咲』のメンバーカード1枚をこのメンバーの下に置く。
//!
//! The axes of this plain filtered move: the cost bound is INCLUSIVE at 9 and
//! excludes 10, the group filter drops non-虹ヶ咲 members, the source is the
//! waitroom (not the hand), and 「このメンバーの下」 is under_self.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const RINA: &str = "PL!N-PR-026-PR";
const COST_9: &str = "PL!N-PR-003-PR"; // 上原歩夢, cost 9 — the inclusive bound
const COST_10: &str = "PL!N-bp1-003-P"; // 桜坂しずく, cost 10 — one past it
const CHEAP: &str = "PL!N-bp4-001-R"; // 上原歩夢, cost 2
const NON_NIJI: &str = "PL!-sd1-010-SD"; // μ's filler

/// What one debut left behind: under-cards at centre, the staged ids in
/// waitroom order, and what is still in the waitroom.
struct Outcome {
    under: Vec<i16>,
    staged: Vec<i16>,
    waitroom: Vec<i16>,
}

/// Debut RINA with `waitroom` loaded and answer the placement prompt with
/// `answer` (a no-op when the move auto-resolves).
fn debut_with(waitroom: &[&str], answer: &[usize]) -> Outcome {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);
    let mut staged = Vec::new();
    for no in waitroom {
        let id = game.id(no);
        game.add_to_discard(id);
        staged.push(id);
    }
    let rina = game.id(RINA);
    game.assert_card_identity(rina, RINA);
    game.add_to_hand(rina);
    game.give_energy(30);
    game.play_to_stage(rina, MemberArea::Center);
    game.drain_choices_strict(&["SelectCard"], answer);
    game.drain_auto_ability_choices();
    Outcome {
        under: game
            .state
            .player1
            .stage
            .get_under_cards(MemberArea::Center)
            .to_vec(),
        staged,
        waitroom: game.state.player1.waitroom.cards.to_vec(),
    }
}

#[test]
fn cost_nine_niji_member_goes_under() {
    let o = debut_with(&[COST_9], &[0]);
    assert_eq!(
        o.under,
        vec![o.staged[0]],
        "コスト9以下 is inclusive: a cost-9 虹ヶ咲 member is placeable"
    );
    assert!(
        !o.waitroom.contains(&o.staged[0]),
        "the placed card left the waitroom"
    );
}

#[test]
fn cost_ten_niji_member_is_not_taken() {
    let o = debut_with(&[COST_10], &[0]);
    assert!(
        o.under.is_empty(),
        "コスト9以下 excludes cost 10; nothing may be placed"
    );
    assert!(
        o.waitroom.contains(&o.staged[0]),
        "the rejected card stays in the waitroom"
    );
}

#[test]
fn cheap_niji_member_goes_under() {
    let o = debut_with(&[CHEAP], &[0]);
    assert_eq!(
        o.under,
        vec![o.staged[0]],
        "a cost-2 虹ヶ咲 member is within the bound"
    );
}

#[test]
fn non_niji_member_is_not_taken() {
    let o = debut_with(&[NON_NIJI], &[0]);
    assert!(
        o.under.is_empty(),
        "『虹ヶ咲』のメンバーカード only: a μ's member is excluded"
    );
    assert!(o.waitroom.contains(&o.staged[0]));
}

#[test]
fn a_mix_takes_only_the_niji_member() {
    let o = debut_with(&[NON_NIJI, CHEAP], &[0]);
    assert_eq!(
        o.under,
        vec![o.staged[1]],
        "of two waitroom members only the 虹ヶ咲 one is taken"
    );
    assert!(
        o.waitroom.contains(&o.staged[0]),
        "the non-虹ヶ咲 member is left behind"
    );
}

#[test]
fn two_eligible_members_prompt_and_the_answer_picks_who() {
    let o = debut_with(&[COST_9, CHEAP], &[1]);
    assert_eq!(
        o.under,
        vec![o.staged[1]],
        "the second offered card was chosen, so the answer (not the pick order) decides"
    );
    assert!(
        o.waitroom.contains(&o.staged[0]),
        "the unchosen eligible card stays in the waitroom"
    );
}

#[test]
fn the_placement_is_under_self_not_under_another_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);
    let other = game.id(NON_NIJI);
    game.state.player1.stage.stage[MemberArea::LeftSide.to_index()] = other;
    let cheap = game.id(CHEAP);
    game.add_to_discard(cheap);
    let rina = game.id(RINA);
    game.add_to_hand(rina);
    game.give_energy(30);
    game.play_to_stage(rina, MemberArea::Center);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state
            .player1
            .stage
            .get_under_cards(MemberArea::Center)
            .to_vec(),
        vec![cheap],
        "precondition: the member landed under Rina"
    );
    assert!(
        game.state
            .player1
            .stage
            .get_under_cards(MemberArea::LeftSide)
            .is_empty(),
        "under_self: the card belongs under the member who gained the ability"
    );
}
