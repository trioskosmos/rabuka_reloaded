//! PL!N-sd1-001-P/SD/SD2 上原歩夢 登場 (idx 228).
//!
//! 「{{toujyou.png|登場}}自分のデッキの上からカードを5枚見る。その中から『虹ヶ咲』の
//! ライブカードを1枚まで公開して手札に加えてもよい。残りを控え室に置く。」
//!
//! Driven through the REAL debut (`play_to_stage`, no synthetic trigger). This is
//! the live-card mirror of 米女メイ's look-5 (idx 159): the select filters on
//! `card_type: live_card` AND `group_names: ["虹ヶ咲"]`, so both directions are
//! pinned — a 虹ヶ咲 MEMBER in the window is excluded, a non-虹ヶ咲 live is
//! excluded. 「1枚まで」 (max) is pinned with TWO eligible lives in the window:
//! exactly one may leave.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const AYUMU: &str = "PL!N-sd1-001-P";
/// 『虹ヶ咲』 live — the legal pick.
const NIJI_LIVE_A: &str = "PL!N-bp1-025-L"; // 虹色Passions！
/// Second 『虹ヶ咲』 live — for the 「1枚まで」 boundary.
const NIJI_LIVE_B: &str = "PL!N-bp1-026-L"; // Poppin' Up!
/// 『虹ヶ咲』 member — right group, wrong card_type (must be excluded).
const NIJI_MEMBER: &str = "PL!N-PR-003-PR";
/// μ's live — right card_type, wrong group (must be excluded).
const MUSE_LIVE: &str = "PL!-sd1-019-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Seed Ayumu in hand with energy, put the 5-card look window on deck top, and
/// perform the REAL debut. Caller answers the prompts afterwards.
fn debut_with_look_window(game: &mut TestGame, top5: [i16; 5]) {
    let ayumu = game.id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    let deck_filler = game.id(FILLER);
    fill_decks(game, deck_filler);
    for &cid in top5.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }
    game.add_to_hand(ayumu);
    game.give_energy(20);

    game.play_to_stage(ayumu, MemberArea::Center);
}

#[test]
fn ayumu_sd1_debut_takes_one_niji_live_rest_to_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niji_live = game.id(NIJI_LIVE_A);
    let niji_member = game.id(NIJI_MEMBER);
    let muse_live = game.id(MUSE_LIVE);
    let filler_a = game.id(FILLER);
    let filler_b = game.id(FILLER);
    game.assert_card_in_group(niji_live, "虹ヶ咲", "legal pick must be 虹ヶ咲");
    assert!(
        game.db.get_card(niji_live).unwrap().is_live(),
        "the legal pick must be a live card"
    );
    game.assert_card_in_group(muse_live, "μ's", "wrong-group live distractor");

    debut_with_look_window(
        &mut game,
        [niji_live, muse_live, niji_member, filler_a, filler_b],
    );
    // Exactly one eligible candidate → the optional select offers it; take it.
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        hand.contains(&niji_live),
        "the 虹ヶ咲 live must be revealed and added to hand"
    );
    assert!(
        !hand.contains(&niji_member),
        "the 虹ヶ咲 MEMBER is excluded by card_type: live_card"
    );
    assert!(
        !hand.contains(&muse_live),
        "the μ's live is excluded by group_names"
    );
    for &cid in &[muse_live, niji_member, filler_a, filler_b] {
        assert!(
            wr.contains(&cid),
            "残りを控え室に置く: every unselected looked card goes to the waitroom"
        );
    }
}

/// 「1枚まで」 — with TWO 虹ヶ咲 lives in the window, exactly one may leave.
#[test]
fn ayumu_sd1_debut_two_niji_lives_take_at_most_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_a = game.id(NIJI_LIVE_A);
    let live_b = game.id(NIJI_LIVE_B);
    let filler_a = game.id(FILLER);
    let filler_b = game.id(FILLER);
    let filler_c = game.id(FILLER);

    debut_with_look_window(&mut game, [live_a, live_b, filler_a, filler_b, filler_c]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    let taken = [live_a, live_b]
        .iter()
        .filter(|&&c| hand.contains(&c))
        .count();
    assert_eq!(taken, 1, "「1枚まで」: exactly one of the two lives is taken");
    let left_behind = [live_a, live_b]
        .iter()
        .find(|&&c| !hand.contains(&c))
        .copied()
        .unwrap();
    assert!(
        wr.contains(&left_behind),
        "the second 虹ヶ咲 live stays out of hand and goes to the waitroom"
    );
}

/// Declining the optional select discards all five.
#[test]
fn ayumu_sd1_debut_declining_select_discards_all_five() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niji_live = game.id(NIJI_LIVE_A);
    let filler_a = game.id(FILLER);
    let filler_b = game.id(FILLER);
    let filler_c = game.id(FILLER);
    let filler_d = game.id(FILLER);

    debut_with_look_window(&mut game, [niji_live, filler_a, filler_b, filler_c, filler_d]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        !hand.contains(&niji_live),
        "declining must not take the live"
    );
    for &cid in &[niji_live, filler_a, filler_b, filler_c, filler_d] {
        assert!(wr.contains(&cid), "all five looked cards go to the waitroom");
    }
}

/// No 虹ヶ咲 live in the window: the optional select is never offered and all
/// five go to the waitroom without a prompt.
#[test]
fn ayumu_sd1_debut_no_niji_live_discards_all_five_without_prompting() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niji_member = game.id(NIJI_MEMBER);
    let muse_live = game.id(MUSE_LIVE);
    let filler_a = game.id(FILLER);
    let filler_b = game.id(FILLER);
    let filler_c = game.id(FILLER);

    debut_with_look_window(&mut game, [muse_live, niji_member, filler_a, filler_b, filler_c]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    assert!(
        !game.has_pending_choice(),
        "no select prompt when the window holds no 虹ヶ咲 live"
    );
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    for &cid in &[muse_live, niji_member, filler_a, filler_b, filler_c] {
        assert!(wr.contains(&cid), "all five go to the waitroom");
    }
    assert!(
        !game.state.player1.hand.cards.contains(&muse_live)
            && !game.state.player1.hand.cards.contains(&niji_member),
        "nothing moves to hand"
    );
}
