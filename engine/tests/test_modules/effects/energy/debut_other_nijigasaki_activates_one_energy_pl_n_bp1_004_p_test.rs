//! 朝香果林 `PL!N-bp1-004-P/R` ab#0 (登場, idx 450).
//!
//! {{toujyou.png|登場}}自分のステージにほかの『虹ヶ咲』のメンバーがいる場合、
//! エネルギーを1枚アクティブにする。
//!
//! Driven through the REAL debut (`play_to_stage`). The play path pays the cost
//! by flipping already-ACTIVE energy to wait (Rule 5.9), so the clean window is:
//! seed exactly `cost` ACTIVE energy plus spare WAIT-side cards, debut, and read
//! `active_count()`. With the condition met the debut re-activates exactly one
//! of the just-paid cards; with it unmet the count stays 0.
//!
//! The condition is `exclude_self` + group 虹ヶ咲, so three fixtures matter:
//! another 虹ヶ咲 member (fires), a non-虹ヶ咲 member (does not), and Karin
//! alone on stage (does not — she is 虹ヶ咲 herself, but 「ほか」 excludes her).
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KARIN: &str = "PL!N-bp1-004-P"; // cost 4, 登場: activate 1 energy
/// Another 虹ヶ咲 member (宮下 愛) staged as a static ally.
const NIJI_ALLY: &str = "PL!N-bp7-017-N";
const FILLER: &str = "PL!-sd1-010-SD"; // ability-less μ's member
const ENERGY: &str = "LL-E-001-SD";

/// Seed `active` ACTIVE energy (prefix convention) and `inactive` WAIT-side
/// cards; return the active count before the play.
fn seed_energy(game: &mut TestGame, active: usize, inactive: usize) -> u8 {
    for _ in 0..active {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.push_active(e);
    }
    for _ in 0..inactive {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.cards.push(e);
    }
    game.state.player1.energy_zone.active_count()
}

#[test]
fn karin_debut_with_other_nijigasaki_member_activates_one_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let ally = game.id(NIJI_ALLY);
    game.assert_card_in_group(ally, "虹ヶ咲", "the condition is ほかの『虹ヶ咲』");
    game.add_to_stage(MemberArea::LeftSide, ally);

    assert_eq!(seed_energy(&mut game, 4, 2), 4, "setup guard: cost 4 active");

    let karin = game.id(KARIN);
    game.assert_card_identity(karin, KARIN);
    game.add_to_hand(karin);
    game.play_to_stage(karin, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        1,
        "cost 4 paid (active 4 -> 0), then the 登場 activated exactly 1 wait-side card"
    );
    assert_eq!(
        zone.cards.len(),
        6,
        "the 登場 activates, it does not supply: zone length unchanged"
    );
}

#[test]
fn karin_debut_without_other_nijigasaki_member_activates_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // A μ's member is on stage: not 虹ヶ咲, so the condition is unmet.
    let other = game.id(FILLER);
    game.add_to_stage(MemberArea::LeftSide, other);

    assert_eq!(seed_energy(&mut game, 4, 2), 4, "setup guard: cost 4 active");

    let karin = game.id(KARIN);
    game.add_to_hand(karin);
    game.play_to_stage(karin, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        0,
        "no other 虹ヶ咲 member -> nothing is activated after paying"
    );
    assert_eq!(zone.cards.len(), 6, "no card supplied or consumed");
}

#[test]
fn karin_alone_does_not_count_herself() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Empty stage: the only 虹ヶ咲 member is Karin herself after the play.
    assert_eq!(seed_energy(&mut game, 4, 2), 4, "setup guard: cost 4 active");

    let karin = game.id(KARIN);
    game.add_to_hand(karin);
    game.play_to_stage(karin, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        0,
        "「ほかの」 excludes the member itself: alone on stage the condition is unmet"
    );
    assert_eq!(zone.cards.len(), 6, "no card supplied or consumed");
}
