use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// PL!S-bp3-016-N (国木田花丸) Q155:
/// 「自分の成功ライブカード置き場にあるカード1枚につき、ステージにいるこの
///   メンバーのコストを＋１する。」
///
/// Official FAQ Q155 settles both halves:
///   Q. デビューさせるとコストは上がりますか？
///   A. いいえ、されません。この能力はステージにいる場合、コストが＋１されます。
///
/// So the +1 NEVER touches the played card's own deploy cost (the old engine
/// charged `base + 1` here and this test pinned that contradiction), and it
/// DOES apply to the staged copy's own cost — read when that member is the
/// baton-touch replacement.
#[test]
fn q155_deploy_pays_exact_base_success_zone_increase_does_not_apply() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hanamaru = game.id("PL!S-bp3-016-N");
    let live = game.id("PL!-sd1-019-SD");

    let card = game
        .db
        .get_card(hanamaru)
        .expect("Hanamaru card should exist");
    let base_cost = card.cost.unwrap_or(0);

    // One success card — the printed +1 condition holds while she is STAGED.
    game.state.player1.success_live_card_zone.cards.push(live);
    game.add_to_hand(hanamaru);
    game.state.recalculate_constants();

    // In hand, the stage-self text is inactive: no +1 rides the displayed cost.
    assert_eq!(
        game.state.mods.get_cost_modifier(hanamaru),
        0,
        "in-hand copy must not carry the stage-only +1 (Q155: 「ステージにいる
         このメンバー」)"
    );

    game.give_energy(base_cost as usize + 5);
    game.play_to_stage(hanamaru, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        5,
        "exactly base ({base_cost}) paid — the success-zone increase applies
         to the STAGED member's cost, never to the deploy cost (Q155 「いいえ、
        されません」)"
    );

    // Now that she IS staged, the +1 is live on her own cost.
    assert_eq!(
        game.state.mods.get_cost_modifier(hanamaru),
        1,
        "staged copy: +1 per success-live-zone card"
    );
}

/// The other half of Q155: the staged 国木田花丸's raised cost (4 + 1 = 5) is
/// what a baton touch into her area credits toward the incoming member.
#[test]
fn q155_staged_cost_increases_baton_replacement_credit() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let hanamaru = game.id("PL!S-bp3-016-N"); // cost 4
    let live = game.id("PL!-sd1-019-SD");
    let shizuku = game.id("PL!N-sd2-003-SD2"); // cost 9, no discount (live is not 虹ヶ咲)
    let deck_filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, deck_filler);

    game.state.player1.success_live_card_zone.cards.push(live);
    game.add_to_stage(MemberArea::Center, hanamaru);
    game.state.recalculate_constants();
    assert_eq!(game.state.mods.get_cost_modifier(hanamaru), 1);

    game.add_to_hand(shizuku);
    game.give_energy(20);

    // Baton replacing her: 9 − (4 + 1) = 4 paid.
    game.play_to_stage_baton(shizuku, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        16,
        "baton credit uses the raised cost: 9 − 5 = 4 of 20 paid (staged
         base 4 + Q155 +1), not 9 − 4"
    );
}
