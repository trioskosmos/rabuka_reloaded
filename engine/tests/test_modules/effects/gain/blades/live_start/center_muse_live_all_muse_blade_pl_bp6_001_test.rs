//! 高坂穂乃果 `PL!-bp6-001-P` ab#0 (ライブ開始時):
//! 「【センター】自分のライブカード置き場に『μ's』のカードがある場合、ライブ終了時まで、
//!   自分のステージにいるすべての『μ's』のメンバーは{{ブレード}}を得る。」
//!
//! Walked through a REAL live start (`advance_to_phase`), so the 【センター】
//! activation-position gate is the engine's own scan and not bypassed by a manual
//! trigger fire. Branches covered:
//!   * center + a μ's live in the zone -> EVERY μ's member on stage gains 1 blade,
//!     and a non-μ's member gains none;
//!   * a non-μ's live in the zone -> nothing;
//!   * a μ's live but Honoka NOT in the center -> nothing.

use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const HONOKA: &str = "PL!-bp6-001-P";
/// 絢瀬絵里 -- a μ's member (BiBi).
const MUSE_ALLY: &str = "PL!-sd1-002-SD";
/// 虹ヶ咲 member -- not μ's.
const OUTSIDER: &str = "PL!N-bp1-002-P";
/// START:DASH!! -- a μ's live.
const MUSE_LIVE: &str = "PL!-sd1-019-SD";
/// A 虹ヶ咲 live.
const OTHER_LIVE: &str = "PL!N-bp1-026-L";

struct Fixture {
    game: TestGame,
    honoka: i16,
    ally: i16,
    outsider: i16,
}

fn setup(honoka_area: MemberArea) -> Fixture {
    let mut game = TestGame::new(load_real_database());
    let honoka = game.id(HONOKA);
    game.assert_card_identity(honoka, HONOKA);
    let ally = game.id(MUSE_ALLY);
    game.assert_card_in_group(ally, "μ's", "fixture: the ally is a μ's member");
    let outsider = game.id(OUTSIDER);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.stage.set_area(honoka_area, honoka);
    game.state
        .player1
        .stage
        .set_area(if honoka_area == MemberArea::LeftSide { MemberArea::Center } else { MemberArea::LeftSide }, ally);
    game.state.player1.stage.set_area(MemberArea::RightSide, outsider);
    game.give_energy(10);
    Fixture { game, honoka, ally, outsider }
}

/// Walk a real live start with `live_no` as the live card.
fn walk_live_start(f: &mut Fixture, live_no: &str) {
    let live = f.game.id(live_no);
    f.game.add_to_hand(live);
    f.game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    f.game.set_live_card(live);
    f.game.advance_to_phase(Phase::FirstAttackerPerformance);
    f.game.drain_choices_strict(&[], &[]);
}

fn blade(game: &TestGame, cid: i16) -> i16 {
    game.state.mods.get_blade_modifier(cid)
}

#[test]
fn center_with_a_muse_live_grants_a_blade_to_every_muse_member() {
    let mut f = setup(MemberArea::Center);
    f.game.assert_card_in_group(
        f.game.db.get_card_id(MUSE_LIVE).unwrap(),
        "μ's",
        "fixture: the live is μ's",
    );
    walk_live_start(&mut f, MUSE_LIVE);

    assert_eq!(blade(&f.game, f.honoka), 1, "the source μ's member gains a blade");
    assert_eq!(blade(&f.game, f.ally), 1, "「すべての『μ's』のメンバー」 -- the other μ's member too");
    assert_eq!(blade(&f.game, f.outsider), 0, "a non-μ's member gets nothing");
}

#[test]
fn a_non_muse_live_grants_nothing() {
    let mut f = setup(MemberArea::Center);
    let other = f.game.db.get_card_id(OTHER_LIVE).unwrap();
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&f.game.db, other, Some("μ's")),
        "fixture: {OTHER_LIVE} must NOT be μ's"
    );
    walk_live_start(&mut f, OTHER_LIVE);

    assert_eq!(blade(&f.game, f.honoka), 0, "「『μ's』のカードがある場合」 -- a non-μ's live does not qualify");
    assert_eq!(blade(&f.game, f.ally), 0);
}

#[test]
fn outside_the_center_grants_nothing() {
    let mut f = setup(MemberArea::LeftSide);
    walk_live_start(&mut f, MUSE_LIVE);

    assert_eq!(blade(&f.game, f.honoka), 0, "【センター】 -- the ability is silent outside the center");
    assert_eq!(blade(&f.game, f.ally), 0, "no member receives a blade when the gate is closed");
}
