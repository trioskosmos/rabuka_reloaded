//! PL!N-bp1-012-P/R 鐘嵐珠 (常時): 「自分のライブ中のカードが3枚以上あり、その中に
//! 『虹ヶ咲』のライブカードを1枚以上含む場合、ハチ×2 と ブレード×2 を得る。」
//!
//! Both legs of the compound gate: the 3-card floor and the 虹ヶ咲 live presence.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!N-bp1-012-P";
const NIJI_LIVE: &str = "PL!N-sd1-025-SD"; // 虹ヶ咲 live
const MUS_LIVE: &str = "PL!-sd1-020-SD"; // μ's live

/// Stage ME, put `lives` in the live zone (first is 虹ヶ咲 when `niji`), recalc.
fn mods(lives: &[&str]) -> (i16, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    for card in lives {
        let id = game.new_id(card);
        game.state.player1.live_card_zone.cards.push(id);
    }
    game.state.recalculate_constants();
    (
        game.state.mods.get_blade_modifier(me),
        game.state
            .mods
            .get_heart_modifier(me, rabuka_engine::card::HeartColor::All),
    )
}

#[test]
fn three_lives_including_a_nijigasaki_one_grant_both_bonuses() {
    assert_eq!(
        mods(&[NIJI_LIVE, MUS_LIVE, MUS_LIVE]),
        (2, 2),
        "3 lives incl. 虹ヶ咲 -> blade×2 and all-heart×2"
    );
}

#[test]
fn two_lives_are_below_the_floor() {
    assert_eq!(mods(&[NIJI_LIVE, MUS_LIVE]), (0, 0), "2 < 3 lives -> nothing");
}

#[test]
fn three_lives_without_a_nijigasaki_live_grant_nothing() {
    assert_eq!(
        mods(&[MUS_LIVE, MUS_LIVE, MUS_LIVE]),
        (0, 0),
        "no 虹ヶ咲 live among them -> nothing"
    );
}

