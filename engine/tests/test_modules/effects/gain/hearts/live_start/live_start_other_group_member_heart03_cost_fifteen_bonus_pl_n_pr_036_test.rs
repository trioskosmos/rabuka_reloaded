/// PL!N-PR-036-PR 桜坂しずく ab#0 — LiveStart:
///   ライブ終了時まで、自分のステージにいるほかの『虹ヶ咲』のメンバー1人は heart03 を
///   得る。そのメンバーのコストが15以上の場合、さらに heart03 を得る。
///
/// This is one of the two ability cards the 2026-10 re-download ADDED — the old
/// corpus did not have it at all, so it had no test and no coverage row. The
/// second clause is the interesting half: 「そのメンバー」 refers back to the
/// member the FIRST clause chose, and it must add to that same member rather
/// than to the source or to a fresh pick.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const SHIZUKU: &str = "PL!N-PR-036-PR"; // 桜坂しずく, cost 2, 『虹ヶ咲』
const COST_FIFTEEN: &str = "PL!N-bp7-003-P"; // 桜坂しずく, cost 15, 『虹ヶ咲』
const COST_THIRTEEN: &str = "PL!N-bp7-002-P"; // 中須かすみ, cost 13, 『虹ヶ咲』

/// Fire the card's ライブ開始時 ability, taking the id from the database so this
/// test cannot go stale when the corpus text is respaced or reworded.
fn fire_live_start(game: &mut TestGame, cid: i16) {
    let ability_id = {
        let card = game.db.get_card(cid).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
            .unwrap_or_else(|| panic!("card {} lacks a ライブ開始時 ability", card.card_no));
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let card_no = game.db.get_card(cid).unwrap().card_no.to_string();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card_no),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
}

fn heart03(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart03)
}

#[test]
fn other_group_member_at_cost_fifteen_gains_two_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let src = game.id(SHIZUKU);
    let ally = game.id(COST_FIFTEEN);
    game.state.player1.stage.stage = [src, ally, -1];

    fire_live_start(&mut game, src);

    assert_eq!(heart03(&game, ally), 2, "cost 15 -> base + bonus = 2 heart03");
    assert_eq!(heart03(&game, src), 0, "「ほかの」 excludes the source");
}

#[test]
fn other_group_member_below_cost_fifteen_gains_one_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let src = game.id(SHIZUKU);
    let ally = game.id(COST_THIRTEEN);
    game.state.player1.stage.stage = [src, ally, -1];

    fire_live_start(&mut game, src);

    assert_eq!(heart03(&game, ally), 1, "cost 13 -> base only");
}

#[test]
fn no_other_group_member_grants_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let src = game.id(SHIZUKU);
    let outsider = game.id("PL!S-sd1-001-SD"); // Aqours, not 『虹ヶ咲』
    game.state.player1.stage.stage = [src, outsider, -1];

    fire_live_start(&mut game, src);

    assert_eq!(heart03(&game, src), 0);
    assert_eq!(heart03(&game, outsider), 0, "non-『虹ヶ咲』 is not a target");
}

#[test]
fn the_bonus_lands_on_the_chosen_member_not_the_source() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let src = game.id(SHIZUKU);
    let ally = game.id(COST_FIFTEEN);
    game.state.player1.stage.stage = [src, ally, -1];

    fire_live_start(&mut game, src);

    // 「そのメンバーのコストが15以上の場合」 — そのメンバー is the one clause 1 chose.
    // Reading it as a fresh pick would put a heart03 on the source too.
    assert_eq!(heart03(&game, ally), 2);
    assert_eq!(heart03(&game, src), 0);
}
