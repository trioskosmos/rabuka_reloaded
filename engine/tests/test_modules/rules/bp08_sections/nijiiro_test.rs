//! PL!N-bp8-025-L 虹色Passions！ — ライブ成功時: draw per member holding an
//! energy card. Split out of `ver109_bp08_test.rs` (section 28); assertions
//! unchanged. The unit is a MEMBER THAT HOLDS AN ENERGY CARD UNDER IT — not a
//! member, and not an energy card.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const NIJIIRO: &str = "PL!N-bp8-025-L"; // live, ab#0: draw per member with energy under
const ENERGY_CARD: &str = "PL!-PR-019-PR";
const NIJI_MEMBER_A: &str = "PL!N-bp1-018-N"; // 虹ヶ咲 member, no printed ability
const NIJI_MEMBER_B: &str = "PL!N-bp1-020-N"; // second 虹ヶ咲 member
const OTHER_GROUP_MEMBER: &str = "PL!SP-sd1-002-SD"; // Liella! member

/// Stage the live plus `staged`, where each entry is (member, optional card to
/// put UNDER it), then fire the live's ライブ成功時 and report how many cards the
/// hand gained.
fn nijiiro_draw(staged: &[(&str, Option<&str>)]) -> usize {
    let areas = [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide];
    let mut game = setup();
    let live = game.id(NIJIIRO);
    game.state.player1.live_card_zone.cards.push(live);
    for (slot, (no, under)) in staged.iter().enumerate() {
        let id = game.id(no);
        game.add_to_stage(areas[slot], id);
        if let Some(under_no) = under {
            let under_id = game.id(under_no);
            game.state.player1.stage.under_cards[slot].push(under_id);
        }
    }
    let before = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_auto_ability_choices();
    game.state.player1.hand.cards.len() - before
}

#[test]
fn nijiiro_draws_one_for_a_member_holding_an_energy_card() {
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, Some(ENERGY_CARD))]),
        1,
        "one 『虹ヶ咲』 member with an energy card under it → one card"
    );
}

#[test]
fn nijiiro_draws_one_per_qualifying_member() {
    assert_eq!(
        nijiiro_draw(&[
            (NIJI_MEMBER_A, Some(ENERGY_CARD)),
            (NIJI_MEMBER_B, Some(ENERGY_CARD)),
        ]),
        2,
        "「1人につき」 — two qualifying members draw two"
    );
}

#[test]
fn nijiiro_draws_nothing_for_a_member_with_an_empty_stack() {
    // THE DISCRIMINATOR: the member IS 虹ヶ咲 and IS staged, so a plain
    // `per_unit_type: "member"` count returns 1 here.
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, None)]),
        0,
        "「エネルギーカードが下にある」 — an empty stack does not qualify"
    );
}

#[test]
fn nijiiro_draws_nothing_when_the_card_under_is_not_an_energy_card() {
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, Some(NIJI_MEMBER_B))]),
        0,
        "「エネルギーカードが下にある」 — a member card under it does not qualify"
    );
}

#[test]
fn nijiiro_ignores_members_of_another_group() {
    assert_eq!(
        nijiiro_draw(&[(OTHER_GROUP_MEMBER, Some(ENERGY_CARD))]),
        0,
        "「『虹ヶ咲』のメンバー」 — a Liella! member does not count"
    );
}

#[test]
fn nijiiro_counts_only_the_qualifying_member_among_several() {
    assert_eq!(
        nijiiro_draw(&[
            (NIJI_MEMBER_A, Some(ENERGY_CARD)),
            (NIJI_MEMBER_B, None),
            (OTHER_GROUP_MEMBER, Some(ENERGY_CARD)),
        ]),
        1,
        "one qualifying member out of three staged → exactly one card"
    );
}
