//! Tiny Stars `PL!SP-bp1-024-L` ab#0 (ライブ開始時, idx 621):
//!
//! 「ライブ終了時まで、自分のステージにいる「澁谷かのん」1人はheart05+bladeを、
//!   「唐 可可」1人はheart01+bladeを得る。」
//!
//! The effect is a sequence of four gains, each filtered by a printed CHARACTER
//! name. Staging only one of the two names cannot tell a name filter from
//! "grant to everybody", so both named members AND an unrelated member are on
//! stage together, and every grant is asserted by colour and by card.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const TINY_STARS: &str = "PL!SP-bp1-024-L";
const KANON: &str = "PL!SP-sd1-001-SD"; // 澁谷かのん
const KEKE: &str = "PL!SP-sd1-002-SD"; // 唐 可可
const UNRELATED: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, neither printed name
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn tiny_stars_live_start_grants_each_named_member_its_own_heart_and_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(TINY_STARS);
    game.assert_card_identity(live, TINY_STARS);
    game.state.player1.live_card_zone.cards.push(live);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);

    let kanon = game.id(KANON);
    let keke = game.id(KEKE);
    let unrelated = game.id(UNRELATED);
    game.assert_card_identity(kanon, KANON);
    game.assert_card_identity(keke, KEKE);
    game.state.player1.stage.stage = [kanon, keke, unrelated];

    fire_live_start(&mut game, live);
    game.drain_choices_strict(&[], &[]);

    // 澁谷かのん: heart05 + one blade.
    assert_eq!(
        game.state.mods.get_heart_modifier(kanon, HeartColor::Heart05),
        1,
        "「澁谷かのん」1人はheart05を得る"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanon),
        1,
        "and one blade"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kanon, HeartColor::Heart01),
        0,
        "唐 可可's heart01 is not hers"
    );

    // 唐 可可: heart01 + one blade.
    assert_eq!(
        game.state.mods.get_heart_modifier(keke, HeartColor::Heart01),
        1,
        "「唐 可可」1人はheart01を得る"
    );
    assert_eq!(game.state.mods.get_blade_modifier(keke), 1, "and one blade");
    assert_eq!(
        game.state.mods.get_heart_modifier(keke, HeartColor::Heart05),
        0,
        "澁谷かのん's heart05 is not hers"
    );

    // A member with neither printed name gains nothing at all.
    assert_eq!(
        game.state.mods.get_heart_modifier(unrelated, HeartColor::Heart05),
        0,
        "the name filter must exclude an unrelated member (heart05)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(unrelated, HeartColor::Heart01),
        0,
        "the name filter must exclude an unrelated member (heart01)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(unrelated),
        0,
        "the name filter must exclude an unrelated member (blade)"
    );
}
