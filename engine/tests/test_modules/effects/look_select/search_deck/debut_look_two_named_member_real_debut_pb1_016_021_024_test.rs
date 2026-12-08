//! Real-debut coverage for the three N-pb1 「デッキの上からカードを2枚見る」
//! abilities: look at the top two, optionally reveal one named member to hand,
//! and sweep the leftover looked cards to the waitroom.
//!
//! The pre-existing file pinned these IR clauses only through synthetic
//! `trigger_auto_ability` / `fire_trigger` dispatch, so the actual 登場 path was
//! never driven. Every test here plays the member from hand with `play_to_stage`.
//!
//! @covers PL!N-pb1-016 trigger = 登場
//! @covers PL!N-pb1-021 trigger = 登場
//! @covers PL!N-pb1-024 trigger = 登場
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const KARIN_HOLDER: &str = "PL!N-pb1-016-R";
const KARIN_SEED: &str = "PL!N-bp1-004-R";
const RINA_HOLDER: &str = "PL!N-pb1-021-R";
const RINA_SEED: &str = "PL!N-pb1-021-R";
const LANZHU_HOLDER: &str = "PL!N-pb1-024-R";
const LANZHU_SEED: &str = "PL!N-pb1-024-R";
const WRONG_MEMBER: &str = "PL!N-bp1-018-N"; // 近江彼方 — none of the three names

/// Play `holder` from hand into an empty centre slot with `top` waiting on the
/// deck (first entry is the top card). Returns the game, the holder id, and the
/// exact ids inserted on top so assertions never depend on card-number strings.
fn debut_with_top(holder: &str, top: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    let holder_id = game.id(holder);
    game.assert_card_identity(holder_id, holder);
    game.state.player1.hand.cards.push(holder_id);
    game.give_energy(10);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let seeds: Vec<i16> = top.iter().map(|c| game.new_id(c)).collect();
    for &id in seeds.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, id);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(holder_id, MemberArea::Center);
    (game, holder_id, seeds)
}

/// Answer the optional named-member look by taking the offered card.
fn take_offered_look(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        match kind.as_str() {
            "SelectCard" | "SelectAutoAbility" => game.select_indices(&[0]),
            _ => panic!(
                "unexpected prompt {kind}: {}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(
        guard < 20,
        "the debut look must fully resolve, not park prompts"
    );
}

/// Decline every optional prompt, but fail loudly if a named-member `SelectCard`
/// is offered when the looked two contain no matching member.
fn decline_look_without_offer(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        assert_ne!(
            kind, "SelectCard",
            "no named member in the looked two → no card selection may be offered: {}",
            game.pending_choice_summary()
        );
        game.select_indices(&[]);
    }
    assert!(guard < 20, "the debut look must fully resolve");
}

fn in_zone(zone: &[i16], id: i16) -> bool {
    zone.contains(&id)
}

#[test]
fn karin_debut_takes_named_member_and_sweeps_the_other() {
    let (mut game, _, seeds) = debut_with_top(KARIN_HOLDER, &[KARIN_SEED, WRONG_MEMBER]);
    take_offered_look(&mut game);

    assert!(
        in_zone(&game.state.player1.hand.cards, seeds[0]),
        "「朝香果林」 member from the looked two reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "the unchosen looked card is swept to the waitroom"
    );
}

#[test]
fn karin_debut_with_no_named_member_adds_nothing() {
    let (mut game, _, seeds) = debut_with_top(KARIN_HOLDER, &[WRONG_MEMBER, WRONG_MEMBER]);
    decline_look_without_offer(&mut game);

    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[0])
            && !in_zone(&game.state.player1.hand.cards, seeds[1]),
        "no 朝香果林 among the looked two → neither card reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[0])
            && in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "「残りを控え室に置く」 sweeps both looked cards when nothing is taken"
    );
}

#[test]
fn rina_debut_takes_named_member_and_sweeps_the_other() {
    let (mut game, _, seeds) = debut_with_top(RINA_HOLDER, &[RINA_SEED, WRONG_MEMBER]);
    take_offered_look(&mut game);

    assert!(
        in_zone(&game.state.player1.hand.cards, seeds[0]),
        "「天王寺璃奈」 member from the looked two reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "the unchosen looked card is swept to the waitroom"
    );
}

#[test]
fn rina_debut_with_no_named_member_adds_nothing() {
    let (mut game, _, seeds) = debut_with_top(RINA_HOLDER, &[WRONG_MEMBER, "PL!N-bp7-012-R"]);
    decline_look_without_offer(&mut game);

    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[0])
            && !in_zone(&game.state.player1.hand.cards, seeds[1]),
        "no 天王寺璃奈 among the looked two → neither card reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[0])
            && in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "both looked cards go to the waitroom when the named member is absent"
    );
}

#[test]
fn lanzhu_debut_takes_named_member_and_sweeps_the_other() {
    let (mut game, _, seeds) = debut_with_top(LANZHU_HOLDER, &[LANZHU_SEED, WRONG_MEMBER]);
    take_offered_look(&mut game);

    assert!(
        in_zone(&game.state.player1.hand.cards, seeds[0]),
        "「鐘 嵐珠」 member from the looked two reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "the unchosen looked card is swept to the waitroom"
    );
}

#[test]
fn lanzhu_debut_with_no_named_member_adds_nothing() {
    let (mut game, _, seeds) = debut_with_top(LANZHU_HOLDER, &[WRONG_MEMBER, WRONG_MEMBER]);
    decline_look_without_offer(&mut game);

    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[0])
            && !in_zone(&game.state.player1.hand.cards, seeds[1]),
        "no 鐘 嵐珠 among the looked two → neither card reaches hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[0])
            && in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "both looked cards go to the waitroom when the named member is absent"
    );
}

/// Boundary: the look is exactly two cards. A matching member sitting third
/// from the top must stay in the deck while the two looked cards are swept.
#[test]
fn karin_debut_look_window_stops_at_two() {
    let (mut game, _, seeds) = debut_with_top(KARIN_HOLDER, &[WRONG_MEMBER, WRONG_MEMBER, KARIN_SEED]);
    decline_look_without_offer(&mut game);

    assert!(
        in_zone(&game.state.player1.main_deck.cards, seeds[2]),
        "the third card is outside the look-2 window and stays in the deck"
    );
    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[2]),
        "a matching member beyond the window must not reach hand"
    );
    assert!(
        in_zone(&game.state.player1.waitroom.cards, seeds[0])
            && in_zone(&game.state.player1.waitroom.cards, seeds[1]),
        "both cards inside the window are swept"
    );
}

#[test]
fn rina_debut_look_window_stops_at_two() {
    let (mut game, _, seeds) =
        debut_with_top(RINA_HOLDER, &[WRONG_MEMBER, WRONG_MEMBER, RINA_SEED]);
    decline_look_without_offer(&mut game);

    assert!(
        in_zone(&game.state.player1.main_deck.cards, seeds[2]),
        "the third card stays in the deck: the look window is exactly two"
    );
    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[2]),
        "a 天王寺璃奈 beyond the look window must not reach hand"
    );
}

#[test]
fn lanzhu_debut_look_window_stops_at_two() {
    let (mut game, _, seeds) =
        debut_with_top(LANZHU_HOLDER, &[WRONG_MEMBER, WRONG_MEMBER, LANZHU_SEED]);
    decline_look_without_offer(&mut game);

    assert!(
        in_zone(&game.state.player1.main_deck.cards, seeds[2]),
        "the third card stays in the deck: the look window is exactly two"
    );
    assert!(
        !in_zone(&game.state.player1.hand.cards, seeds[2]),
        "a 鐘 嵐珠 beyond the look window must not reach hand"
    );
}
