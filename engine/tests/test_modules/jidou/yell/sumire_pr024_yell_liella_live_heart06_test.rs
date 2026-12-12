//! 平安名すみれ `PL!SP-PR-024-PR` ab#0 (自動, idx 1019):
//! 「自分がエールしたとき、エールにより公開された自分のカードの中に、
//! スコアを持つ『Liella!』のライブカードが1枚以上ある場合、ライブ
//! 終了時まで、heart06を得る」
//!
//! Real yell walks (cycle 113, Q112 idiom): a scoring live yells over a
//! seeded deck; the grant is read DURING the live (it expires at live
//! end). The reveal pool is the whole deck top, so the revealed set is
//! known exactly.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const SUMIRE: &str = "PL!SP-PR-024-PR";
const LIVE_CARD: &str = "PL!S-bp3-020-L"; // real score -> real yell
const LIELLA_LIVE: &str = "PL!SP-bp1-023-L"; // Liella! live, score 9
const NON_LIELLA: &str = "PL!S-sd1-003-SD"; // Aqours member, no score

fn advance_into_live(game: &mut TestGame, live_card: &str) {
    for _ in 0..5 {
        game.pass();
    }
    let live = game.id(live_card);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    for _ in 0..3 {
        game.pass();
        let seen = game.drain_choices();
        assert!(
            seen.iter().all(|k| *k == "SelectAutoAbility"),
            "performance-entry drains may only meet auto-ability ordering prompts, got {seen:?}"
        );
    }
}

fn build(game: &mut TestGame, deck_card: &str) -> (i16, i16) {
    let sumire = game.id(SUMIRE);
    game.assert_card_identity(sumire, SUMIRE);
    game.state.player1.stage.stage = [game.new_id("PL!S-sd1-003-SD"), sumire, -1];
    let d = game.id(deck_card);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(d);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);
    (sumire, d)
}

#[test]
fn sumire_pr024_real_yell_revealing_liella_score_live_grants_heart06() {
    let mut game = TestGame::new(load_real_database());
    let (sumire, target) = build(&mut game, LIELLA_LIVE);
    game.assert_card_in_group(target, "Liella!", "fixture: revealed live is Liella!");
    let score = game.db.get_card(target).and_then(|c| c.score).unwrap_or(0);
    assert!(score > 0, "precondition: revealed live has a score (got {score})");
    assert_eq!(
        game.state.mods.get_heart_modifier(sumire, HeartColor::Heart06),
        0,
        "precondition: no heart before the live"
    );

    advance_into_live(&mut game, LIVE_CARD);
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        !game.state.initial_yell_revealed_cards.is_empty(),
        "a real yell revealed cards"
    );
    assert!(
        game.state.initial_yell_revealed_cards.contains(&target),
        "the revealed pool contains the Liella! score live"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(sumire, HeartColor::Heart06),
        1,
        "yell revealing a Liella! score live grants heart06 during the live"
    );
}

#[test]
fn sumire_pr024_real_yell_without_liella_live_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (sumire, _deck_card) = build(&mut game, NON_LIELLA);

    advance_into_live(&mut game, LIVE_CARD);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        !game.state.initial_yell_revealed_cards.is_empty(),
        "precondition: a real yell still happened; only the pool differs"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(sumire, HeartColor::Heart06),
        0,
        "no Liella! score live revealed -> no heart06"
    );
}
