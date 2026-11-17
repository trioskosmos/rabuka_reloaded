use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

#[test]
fn pl_s_pb1_020_l_aqours_heart04_total_ten_grants_two_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-pb1-020-L");
    game.state.player1.live_card_zone.cards.push(live);

    let a1 = game.id("PL!S-bp5-007-R");
    let a2 = game.new_id("PL!S-bp5-007-R");
    game.state.player1.stage.stage[0] = a1;
    game.state.player1.stage.stage[1] = a2;

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "combined printed heart04 = 10 -> score +2"
    );
}

/// The positive reached 10 with two 5-heart04 members and the negative sat
/// at 5, so a threshold of 6 through 10 passed both. These three Aqours
/// members total exactly 9: one short, with the same group and colour.
#[test]
fn pl_s_pb1_020_l_aqours_heart04_total_nine_grants_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-pb1-020-L");
    game.state.player1.live_card_zone.cards.push(live);

    let five = game.id("PL!S-bp5-007-R"); // heart04 = 5
    let two_a = game.id("PL!S-sd1-003-SD"); // heart04 = 2
    let two_b = game.new_id("PL!S-sd1-003-SD"); // heart04 = 2
    for (i, member) in [five, two_a, two_b].into_iter().enumerate() {
        game.state.player1.stage.stage[i] = member;
    }

    let heart04 = |id: i16| {
        game.db
            .get_card(id)
            .and_then(|c| c.base_heart.as_ref())
            .and_then(|h| h.hearts.get(&rabuka_engine::card::HeartColor::Heart04))
            .copied()
            .unwrap_or(0)
    };
    assert_eq!(
        heart04(five) + heart04(two_a) + heart04(two_b),
        9,
        "precondition: the staged Aqours members must total exactly 9 heart04"
    );

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "heart04 total exactly 9 < 10 -> no score"
    );
}

#[test]
fn pl_s_pb1_020_l_aqours_heart04_total_five_grants_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-pb1-020-L");
    game.state.player1.live_card_zone.cards.push(live);

    let a1 = game.id("PL!S-bp5-007-R");
    game.state.player1.stage.stage[0] = a1;

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "combined printed heart04 = 5 -> no score"
    );
}
