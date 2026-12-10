//! 上原歩夢 `PL!N-bp7-013-N` ab#0 (登場, idx 891):
//! 「自分のステージに『A·ZU·NA』のメンバーが3人いる場合、カードを1枚引く」
//!
//! Real debuts (cycle 99). Ayumu is herself A·ZU·NA, so two staged
//! peers + her debut make three (fires); one peer + her makes two
//! (no draw). Hand accounting: the played card leaves hand, then the
//! draw (if any) lands.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const AYUMU: &str = "PL!N-bp7-013-N"; // cost 2, A·ZU·NA
const SHIZUKU: &str = "PL!N-bp7-015-N"; // 桜坂しずく, A·ZU·NA
const SETSUNA: &str = "PL!N-bp7-019-N"; // 優木せつ菜, A·ZU·NA

fn setup(game: &mut TestGame, peers: &[&str]) -> i16 {
    fill_decks_default(game);
    let ayumu = game.id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    game.assert_card_in_group(ayumu, "A\u{30fb}ZU\u{30fb}NA", "fixture: Ayumu is A・ZU・NA");
    assert_eq!(
        game.db.get_card(ayumu).and_then(|c| c.cost),
        Some(2),
        "fixture: Ayumu printed cost 2"
    );
    game.add_to_hand(ayumu);
    game.give_energy(20);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in peers.iter().enumerate() {
        let id = game.id(no);
        game.assert_card_in_group(id, "A\u{30fb}ZU\u{30fb}NA", "fixture: peer is A・ZU・NA");
        game.add_to_stage(areas[i], id);
    }
    ayumu
}

#[test]
fn ayumu_debut_with_three_azuna_total_draws_one() {
    let mut game = TestGame::new(load_real_database());
    // Two A·ZU·NA peers staged + Ayumu herself = 3 at debut resolution.
    let ayumu = setup(&mut game, &[SHIZUKU, SETSUNA]);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(ayumu, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        ayumu,
        "precondition: Ayumu really debuted at Center"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "3 A·ZU·NA total -> played card replaced by the draw"
    );
}

#[test]
fn ayumu_debut_with_two_azuna_total_draws_nothing() {
    let mut game = TestGame::new(load_real_database());
    // One A·ZU·NA peer + Ayumu herself = 2 < 3.
    let ayumu = setup(&mut game, &[SHIZUKU]);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(ayumu, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        ayumu,
        "precondition: Ayumu really debuted at Center"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "2 A·ZU·NA total -> no draw, hand down by the played card"
    );
}
