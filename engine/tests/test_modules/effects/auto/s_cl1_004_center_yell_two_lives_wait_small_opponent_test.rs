//! PL!S-cl1-004-CL 黒澤ダイヤ — 自動 [センター] ターン1回, a yell-triggered wait on an
//! opponent member whose ORIGINAL heart total is 4 or less.
//!
//! {{jidou.png|自動}}[センター]{{turn1.png|ターン1回}}自分がエールしたとき、エールにより公開された
//! 自分のカードの中にライブカードが2枚以上ある場合、相手のステージにいる元々持つハートの数が
//! 4つ以下のメンバー1人をウェイトにする。
//!
//! Four clauses, each pinned separately:
//!
//! | clause | fixture | what a broken implementation does |
//! |---|---|---|
//! | ライブカードが2枚以上 | 2 lives vs 1 live revealed | fires on a single live |
//! | 元々持つハートの数が4つ以下 | 2-heart member vs 6-heart member | waits the big one |
//! | 相手のステージ | the target is p2's stage | waits own members |
//! | [センター] | the host at centre vs left | fires off-centre |
//!
//! The 「元々持つ」 (ORIGINAL) qualifier matters: the parse carries
//! `original_value: true`, so a heart MODIFIER on the target must not change
//! whether it qualifies. That is exercised by giving the 6-heart fixture a
//! negative modifier in the negative test — it stays over the bound.
//!
//! The auto is driven directly (yell_occurred + revealed_cards + the Auto
//! trigger), the same shape the other yell-triggered auto tests use.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-cl1-004-CL";
/// A live card (未来の僕らは知ってるよ) — two copies satisfy 「ライブカードが2枚以上」.
const LIVE: &str = "PL!S-sd1-019-SD";
/// Member, base_heart total 2 — under the 4 bound.
const SMALL: &str = "PL!-PR-001-PR";
/// Member, base_heart total 6 — over the bound.
const BIG: &str = "LL-bp2-001-R＋";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

fn trigger_auto(game: &mut TestGame, dia: i16) {
    let card = game.state.card_database.get_card(dia).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("自動"))
        .expect("PL!S-cl1-004-CL should have a 自動 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(dia),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// Stage ダイヤ at `area` (centre unless a test moves her), seed the yell, and put
/// `small`/`big` on the OPPONENT's stage.
fn setup(game: &mut TestGame, area: MemberArea, lives_revealed: usize) -> (i16, i16, i16) {
    let dia = game.id(DIA);
    let small = game.id(SMALL);
    let big = game.id(BIG);
    let live = game.id(LIVE);
    let filler = game.new_id("PL!-sd1-010-SD");
    for _ in 0..15 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    match area {
        MemberArea::Center => game.state.player1.stage.stage[1] = dia,
        MemberArea::LeftSide => game.state.player1.stage.stage[0] = dia,
        MemberArea::RightSide => game.state.player1.stage.stage[2] = dia,
    }
    // Opponent stage: the small member at centre, the big one at left.
    game.state.player2.stage.stage = [-1, -1, -1];
    game.state.player2.stage.stage[0] = big;
    game.state.player2.stage.stage[1] = small;

    game.state.clear_revealed_cards();
    for _ in 0..lives_revealed {
        game.state.push_revealed_card(live, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    game.state.yell_occurred = true;
    game.state.current_phase = rabuka_engine::game_state::Phase::Main;
    (dia, small, big)
}

fn is_wait(game: &TestGame, cid: i16) -> bool {
    game.state
        .mods
        .get_orientation_modifier(cid)
        .is_some_and(|o| o == "wait")
}

/// Two lives revealed + a qualifying small member on the opponent's stage → the
/// small member is waited and the 6-heart one is not a candidate.
#[test]
fn cl1_004_two_lives_revealed_waits_the_small_opponent_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (dia, small, big) = setup(&mut game, MemberArea::Center, 2);

    trigger_auto(&mut game, dia);

    // Exactly ONE opponent member satisfies the ≤4-heart bound, so the engine
    // resolves the pick itself and raises no prompt. The candidate filter is
    // therefore pinned by the OUTCOME below: the small member is waited and the
    // 6-heart one is not.
    assert!(
        !game.has_pending_choice(),
        "a single legal candidate needs no choice prompt, got {:?}",
        game.pending_choice_summary()
    );
    assert!(
        is_wait(&game, small),
        "the ≤4-heart opponent member (base 2) must be waited, waitroom/stage={:?}",
        game.state
            .player2
            .stage
            .stage
            .iter()
            .map(|&c| if c == -1 { "-".to_string() } else { card_no_of(&game, c) })
            .collect::<Vec<_>>()
    );
    assert!(
        !is_wait(&game, big),
        "the 6-heart member is over the 元々持つハート4つ以下 bound and must not be waited"
    );
}

/// Only ONE live revealed: the condition fails, nothing is waited and no prompt is
/// offered.
#[test]
fn cl1_004_single_live_revealed_does_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (dia, small, big) = setup(&mut game, MemberArea::Center, 1);

    trigger_auto(&mut game, dia);

    assert!(
        !game.has_pending_choice(),
        "one revealed live does not satisfy 「ライブカードが2枚以上」 — no target may be offered"
    );
    assert!(!is_wait(&game, small), "no member may be waited");
    assert!(!is_wait(&game, big), "no member may be waited");
}

/// Off-centre: the [センター] gate blocks the whole ability.
#[test]
fn cl1_004_off_centre_does_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (dia, small, _big) = setup(&mut game, MemberArea::LeftSide, 2);

    trigger_auto(&mut game, dia);

    assert!(
        !game.has_pending_choice(),
        "[センター] gates the ability — off-centre it must not offer a target"
    );
    assert!(!is_wait(&game, small), "no member may be waited off-centre");
}

/// The bound reads the ORIGINAL hearts: a heart modifier that would push the small
/// member's CURRENT total over 4 must not disqualify it (and one that pulls the big
/// member under 4 must not qualify it).
#[test]
fn cl1_004_bound_reads_original_hearts_not_modified() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (dia, small, big) = setup(&mut game, MemberArea::Center, 2);

    // Pull the BIG member's current hearts down and push the SMALL one up.
    game.state.mods.add_heart_modifier(
        big,
        rabuka_engine::card::HeartColor::Heart01,
        -4,
    );
    game.state.mods.add_heart_modifier(
        small,
        rabuka_engine::card::HeartColor::Heart03,
        10,
    );

    trigger_auto(&mut game, dia);

    // The bound reads the printed base, so the modifiers do not change the
    // candidate set: still exactly one legal target, still no prompt. The
    // 元々持つ reading is pinned by the OUTCOME below.
    assert!(
        !game.has_pending_choice(),
        "「元々持つハートの数」 reads the printed base, so the candidate set is still the \
         single 2-heart member and no prompt is needed, got {:?}",
        game.pending_choice_summary()
    );
    assert!(
        is_wait(&game, small),
        "the small member's base is 2 — a +10 modifier does not change the bound test"
    );
    assert!(
        !is_wait(&game, big),
        "the big member's base is 6 — a -4 modifier does not bring it under the bound"
    );
}
