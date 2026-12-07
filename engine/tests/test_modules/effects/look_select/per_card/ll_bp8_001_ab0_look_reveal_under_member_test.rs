//! idx 679 — LL-bp8-001-R＋ (矢澤にこ&宮下 愛&セラス 柳田 リリエンフェルト) ab#0:
//! {{登場}}/{{ライブ成功時}}自分のデッキの上からカードを6枚見る。その中から
//! メンバーカードを1枚公開し、**このメンバーの下に置いて**もよい。残りを控え室に置く。
//!
//! ab#1 (copying 起動/ライブ成功時 from under-cards, ver.1.09 rule 8) is pinned
//! in `rules/ver109_bp08_test.rs`, but nothing drove the ability that FILLS the
//! under-cards pile. Both triggers are pinned here, plus the guard that a
//! member-less window drains wholesale.
//!
//! The pick is a reveal that MOVES the card (into `under_cards`, a stable zone)
//! — the reconcile step must not drain a second copy after the move.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const JOINT: &str = "LL-bp8-001-R＋";
/// A member distinct from the filler, ability-free.
const MEMBER: &str = "PL!HS-PR-007-PR";
/// Member filler (heart01+heart03, no heart04, no abilities).
const FILLER: &str = "PL!-sd1-010-SD";
/// A live (non-member) card — unselectable by 「メンバーカードを1枚」.
const LIVE: &str = "PL!-sd1-020-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id(JOINT);
    game.state.player1.stage.stage[0] = joint;
    game
}

/// Deck top is index 0; `window` lands there in order, prior deck below.
fn stock_window(game: &mut TestGame, window: &[i16]) {
    for &id in window.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, id);
    }
}

fn resolve(game: &mut TestGame, pick: &[usize]) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 100, "non-terminating prompt loop");
        assert_eq!(
            game.pending_choice_type().unwrap_or_default(),
            "SelectCard",
            "unexpected prompt kind while resolving the look/select"
        );
        game.select_indices(pick);
    }
}

#[test]
fn debut_reveals_a_member_under_the_joint_card() {
    let mut game = setup();
    let member = game.id(MEMBER);
    let filler = game.id(FILLER);
    stock_window(&mut game, &[member, filler, filler, filler, filler, filler]);

    // The printed triggers string is COMBINED — `fire_trigger`'s exact match
    // misses it, so it falls back to the parsed trigger mask (see the helper).
    let joint = game.id(JOINT);
    fire_trigger(&mut game, joint, AbilityTrigger::Debut, "登場");
    resolve(&mut game, &[0]);

    assert!(
        game.state.player1.stage.under_cards[0].contains(&member),
        "「このメンバーの下に置いてもよい」 must place the revealed member \
         under the joint card (area 0)"
    );
    assert!(
        game.state.revealed_cards.contains(&member),
        "「公開し」 must register the pick as revealed"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member),
        "the pick moved itself into under_cards — a second copy must not be \
         drained to the waitroom"
    );
    let drained = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .filter(|&&c| c == filler)
        .count();
    assert!(
        drained >= 5,
        "残りを控え室に置く — the five unselected members must reach the waitroom"
    );
}

#[test]
fn live_success_reveals_a_member_under_the_joint_card() {
    let mut game = setup();
    let member = game.id(MEMBER);
    let filler = game.id(FILLER);
    stock_window(&mut game, &[member, filler, filler, filler, filler, filler]);

    let joint = game.id(JOINT);
    fire_trigger(&mut game, joint, AbilityTrigger::LiveSuccess, "ライブ成功時");
    resolve(&mut game, &[0]);

    assert!(
        game.state.player1.stage.under_cards[0].contains(&member),
        "the ライブ成功時 arm must fill the under-cards pile identically"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member),
        "no phantom drain on the live-success path either"
    );
}

#[test]
fn memberless_window_drains_all_six() {
    let mut game = setup();
    let live = game.id(LIVE);
    stock_window(&mut game, &[live, live, live, live, live, live]);

    let joint = game.id(JOINT);
    fire_trigger(&mut game, joint, AbilityTrigger::Debut, "登場");
    resolve(&mut game, &[]);

    assert!(
        game.state.player1.stage.under_cards.iter().all(|a| a.is_empty()),
        "no member in the window → nothing may be placed under the card"
    );
    assert!(
        !game.state.revealed_cards.contains(&live),
        "「メンバーカードを1枚公開し」 cannot reveal a live card"
    );
    let drained = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .filter(|&&c| c == live)
        .count();
    assert!(
        drained >= 6,
        "残りを控え室に置く — all six non-members must reach the waitroom"
    );
}
