//! PL!-bp8-006-P 西木野真姫 — 起動: 「このカードを控え室からデッキの一番下に置く」
//! plus the shared self-cost recovery path (PL!N-bp8-002-P). Split out of
//! `ver109_bp08_test.rs` (section 29); assertions unchanged.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const W7_MAKI: &str = "PL!-bp8-006-P"; // 起動 from discard, E2 + self → deck bottom
const W7_KASUMI_BP8: &str = "PL!N-bp8-002-P"; // same self-cost shape, E1
const W7_MUS_LIVE: &str = "PL!-bp3-020-L"; // μ's live, score 2
const W7_MUS_MEMBER: &str = "PL!-sd1-010-SD"; // μ's member, cost 4
const W7_DOLL_LIVE: &str = "PL!HS-bp2-023-L"; // DOLLCHESTRA / 蓮ノ空 live, score 2

/// Answer the remaining card-selection prompts with their first candidate,
/// naming the kinds so a misrouted prompt fails.
fn w7_drain(game: &mut TestGame) {
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
}

/// Put Maki in the discard with `extra` cards behind her, give 4 energy and
/// activate from the discard. Returns the game plus [maki, extra...] ids.
fn maki_activate(extra: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let maki = game.id(W7_MAKI);
    game.state.player1.waitroom.cards.push(maki);
    let mut ids = vec![maki];
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.give_energy(4);
    game.activate_ability(maki);
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn maki_cost_puts_the_activating_card_on_the_deck_bottom() {
    let (game, ids) = maki_activate(&[W7_MUS_LIVE]);
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(ids[0]),
        "「このカードを控え室からデッキの一番下に置く」 — the COST must move Maki \
         to the deck bottom, not to the hand the effect targets"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "and she leaves the discard"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "and she must never be added to the hand"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「E E」 — exactly two energy were paid out of four"
    );
}

#[test]
fn maki_recovers_a_mus_live_card_from_the_discard() {
    let (game, ids) = maki_activate(&[W7_MUS_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "自分の控え室から『μ's』のライブカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[1]),
        "the live card leaves the discard"
    );
}

#[test]
fn maki_recovers_only_a_mus_live_card() {
    // The wrong card sits FIRST. If `card_type`/`group_names` were dropped,
    // index 0 is handed back and the 蓮ノ空 live goes to hand instead.
    let (game, ids) = maki_activate(&[W7_DOLL_LIVE, W7_MUS_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[2]),
        "the 『μ's』 live is the legal pick"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "「『μ's』のライブカード」 — a 蓮ノ空 / DOLLCHESTRA live is not one"
    );
}

#[test]
fn maki_cannot_recover_a_member_card() {
    let (game, ids) = maki_activate(&[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "「ライブカード」 — a member card is not a legal pick"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "and it stays in the discard"
    );
}

#[test]
fn maki_activation_is_gated_on_being_in_the_discard() {
    let mut game = setup();
    let in_hand = game.id(W7_MAKI);
    let on_stage = game.new_id(W7_MAKI);
    game.state.player1.hand.cards.push(in_hand);
    game.add_to_stage(MemberArea::Center, on_stage);
    game.give_energy(4);
    assert!(
        game.try_activate_ability(in_hand).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from hand"
    );
    assert!(
        game.try_activate_ability(on_stage).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from stage"
    );
    // Positive control: the SAME card in the waitroom DOES activate.
    let in_waitroom = game.new_id(W7_MAKI);
    game.add_to_discard(in_waitroom);
    assert!(
        game.try_activate_ability(in_waitroom).is_ok(),
        "「このカードが控え室にある場合のみ起動できる」 — from the waitroom it works"
    );
}

#[test]
fn the_sibling_discard_self_cost_also_reaches_the_deck_bottom() {
    // PL!N-bp8-002-P shares the exact `sequential_cost` shape (E1 + self from
    // discard → deck_bottom). Prove the fix is on the shared path, not one card.
    let mut game = setup();
    let kasumi = game.id(W7_KASUMI_BP8);
    game.state.player1.waitroom.cards.push(kasumi);
    game.give_energy(1);
    game.activate_ability(kasumi);
    w7_drain(&mut game);
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(kasumi),
        "PL!N-bp8-002-P's self-cost must also land on the deck bottom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E」 — the single energy was paid"
    );
}

#[test]
fn kasumi_activation_gives_a_nijigaku_member_heart03() {
    // The sibling's printed effect is 「自分のステージにいる『虹ヶ咲』のメンバー1人は、
    // heart03 を得る」. Asserting only the cost left the actual effect untested.
    let mut game = setup();
    let kasumi = game.id(W7_KASUMI_BP8);
    game.add_to_discard(kasumi);
    game.give_energy(1);
    let niji = game.id("PL!N-bp1-013-N"); // 上原歩夢, 虹ヶ咲, cost 4
    game.assert_card_identity(niji, "PL!N-bp1-013-N");
    let outsider = game.id(W7_MUS_MEMBER); // μ's member: must not qualify
    game.state.player1.stage.stage = [niji, outsider, -1];

    game.activate_ability(kasumi);
    w7_drain(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(niji, HeartColor::Heart03),
        1,
        "a staged 虹ヶ咲 member gains exactly one heart03"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(outsider, HeartColor::Heart03),
        0,
        "a μ's member fails 「『虹ヶ咲』のメンバー」"
    );
}
