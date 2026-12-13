use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

/// SUNNY DAY SONG (PL!-bp5-021-L) — LiveStart ability with 3 conditional branches.

#[test]
fn sunny_branch1_1_member_triggers_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sunny = game.id("PL!-bp5-021-L");
    let member = game.id("PL!-sd1-005-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.add_to_hand(sunny);
    game.add_to_stage(MemberArea::Center, member);
    // Add enough cards for phase draws + ability draw
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..5 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(sunny);
    advance_to_live_start(&mut game);

    // Branch 1 requires choosing which card to discard from hand.
    // Observed: SelectCard zone=hand count=1 allow_skip=false
    // ("Select 1 card(s) from hand").
    assert!(
        game.has_pending_choice(),
        "Branch 1 hand-discard prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard hand discard"
    );
    game.select_indices(&[0]);

    // Branch 1 fired: at least one card was drawn (from either player's deck)
    // Verify that cards moved: opponent has hand+discard > initial
    let p2_total = game.state.player2.hand.cards.len() + game.state.player2.waitroom.cards.len();
    assert!(p2_total > 0, "P2 should have drawn + discarded cards");
    // Opponent's hand or discard changed (they drew then discarded)
    let p2_total = game.state.player2.hand.cards.len() + game.state.player2.waitroom.cards.len();
    assert!(
        p2_total >= 2,
        "P2 should have drawn + discarded, total cards >= 2"
    );
}

/// Play `live_no` as p1's live through the performance and report how much
/// each player's hand and waitroom grew, plus the live's score modifier.
///
/// Hand size alone CANNOT be probed directly here: the performance window draws
/// for the first attacker regardless of the live card, so a control live with
/// no ライブ開始時 (PL!-sd1-019-SD) grows p1's hand by exactly as much as
/// SUNNY DAY SONG does. The DIFFERENCE between the two lives is the only
/// readable signal for the カードを1枚引く / 手札を1枚控え室に置く tier.
fn live_window_deltas(
    live_no: &str,
    stage_member: Option<&str>,
) -> (usize, usize, usize, usize, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let live = game.id(live_no);
    game.assert_card_identity(live, live_no);
    let filler = game.id("PL!-sd1-013-SD");
    game.add_to_hand(live);
    if let Some(no) = stage_member {
        let m = game.id(no);
        game.state.player1.stage.stage = [-1, m, -1];
    }
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    let p1h = game.state.player1.hand.cards.len();
    let p1w = game.state.player1.waitroom.cards.len();
    let p2h = game.state.player2.hand.cards.len();
    let p2w = game.state.player2.waitroom.cards.len();

    advance_to_live_start(&mut game);
    // Answer the live-start prompts with index 0, dispatching on the Choice so
    // a misrouted prompt fails instead of a blind drain swallowing it.
    let mut _guard = 0;
    while let Some(c) = game.state.get_pending_choice().cloned() {
        _guard += 1;
        assert!(_guard < 8, "SUNNY DAY SONG: runaway prompt");
        match c {
            Choice::SelectCard { .. }
            | Choice::SelectAutoAbility { .. }
            | Choice::SelectTarget { .. } => game.select_indices(&[0]),
            other => panic!("unexpected SUNNY DAY SONG prompt: {other:?}"),
        }
    }

    let live_in_zone = game.state.player1.live_card_zone.cards[0];
    (
        game.state.player1.hand.cards.len() - p1h,
        game.state.player1.waitroom.cards.len() - p1w,
        game.state.player2.hand.cards.len() - p2h,
        game.state.player2.waitroom.cards.len() - p2w,
        game.state.mods.get_score_modifier(live_in_zone),
    )
}

#[test]
fn sunny_branch1_no_members_does_nothing() {
    // No members on p1's stage: SUNNY DAY SONG must behave exactly like a live
    // with no ライブ開始時 at all.
    let (p1h, p1w, p2h, p2w, score) = live_window_deltas("PL!-bp5-021-L", None);
    let (c1h, c1w, c2h, c2w, _) = live_window_deltas("PL!-sd1-019-SD", None);

    assert_eq!(
        (p1h, p1w, p2h, p2w),
        (c1h, c1w, c2h, c2w),
        "with no members on stage the ライブ開始時 must be a no-op: \
         自分のステージにメンバーが1人以上いる場合 … カードを1枚引く / \
         手札を1枚控え室に置く (sunny {p1h}/{p1w}/{p2h}/{p2w} vs \
         control {c1h}/{c1w}/{c2h}/{c2w})"
    );
    assert_eq!(
        score, 0,
        "このカードのスコアを＋１する requires 3+ differently-named members"
    );
}

#[test]
fn sunny_branch1_one_member_draws_for_p1() {
    // One member on stage: tier 1 fires for BOTH players — draw 1 then
    // discard 1 from hand. Net hand delta therefore EQUALS the control
    // live (window draw + branch draw - branch discard = window draw),
    // while each player's WAITROOM gains exactly the discarded card.
    // (This test previously asserted p1 hand > control, which only held
    // while the discard leg wrongly applied to the opponent alone.)
    let (p1h, p1w, p2h, p2w, _s) =
        live_window_deltas("PL!-bp5-021-L", Some("PL!-sd1-010-SD"));
    let (c1h, c1w, c2h, c2w, _) =
        live_window_deltas("PL!-sd1-019-SD", Some("PL!-sd1-010-SD"));

    assert_eq!(
        p1h, c1h,
        "P1 net hand: window draw + branch draw - branch discard == control window draw (sunny {p1h} vs control {c1h})"
    );
    assert_eq!(
        p1w,
        c1w + 1,
        "P1 waitroom gains exactly the branch-1 discarded card vs control (sunny {p1w} vs control {c1w})"
    );
    assert_eq!(
        p2h, c2h,
        "P2 net hand: branch draw - branch discard == control (sunny {p2h} vs control {c2h})"
    );
    assert_eq!(
        p2w,
        c2w + 1,
        "P2 waitroom gains exactly the branch-1 discarded card vs control (sunny {p2w} vs control {c2w})"
    );
}

#[test]
fn sunny_branch3_3_members_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sunny = game.id("PL!-bp5-021-L");
    let honoka = game.id("PL!-sd1-005-SD"); // 星空凛
    let kotori = game.id("PL!-sd1-010-SD"); // 南ことり
    let umi = game.id("PL!-sd1-006-SD"); // 園田海未
    let filler = game.id("PL!-sd1-013-SD");

    game.add_to_hand(sunny);
    game.add_to_stage(MemberArea::Center, honoka);
    game.add_to_stage(MemberArea::LeftSide, kotori);
    game.add_to_stage(MemberArea::RightSide, umi);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..5 {
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(sunny);
    advance_to_live_start(&mut game);

    // Handle pending choices: discard choice from branch 1, then heart target from branch 2
    // Answer the live-start prompts with index 0, dispatching on the Choice so
    // a misrouted prompt fails instead of a blind drain swallowing it.
    let mut _guard = 0;
    while let Some(c) = game.state.get_pending_choice().cloned() {
        _guard += 1;
        assert!(_guard < 8, "SUNNY DAY SONG: runaway prompt");
        match c {
            Choice::SelectCard { .. }
            | Choice::SelectAutoAbility { .. }
            | Choice::SelectTarget { .. } => game.select_indices(&[0]),
            other => panic!("unexpected SUNNY DAY SONG prompt: {other:?}"),
        }
    }

    // Branch 3: score +1 for 3 distinct-name members
    let sunny_id = game.state.player1.live_card_zone.cards[0];
    let score_mod = game.state.mods.get_score_modifier(sunny_id);
    assert_eq!(score_mod, 1, "3 distinct-name members should give +1 score");
}

#[test]
fn sunny_branch3_3_members_duplicate_name_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sunny = game.id("PL!-bp5-021-L");
    let honoka = game.id("PL!-sd1-005-SD"); // 星空凛
    let honoka2 = game.id("PL!-sd1-005-SD"); // same name
    let kotori = game.id("PL!-sd1-010-SD"); // 南ことり
    let filler = game.id("PL!-sd1-013-SD");

    game.add_to_hand(sunny);
    game.add_to_stage(MemberArea::Center, honoka);
    game.add_to_stage(MemberArea::LeftSide, honoka2);
    game.add_to_stage(MemberArea::RightSide, kotori);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..5 {
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(sunny);
    advance_to_live_start(&mut game);

    // Handle pending choices: discard choice from branch 1, then heart target from branch 2
    // Answer the live-start prompts with index 0, dispatching on the Choice so
    // a misrouted prompt fails instead of a blind drain swallowing it.
    let mut _guard = 0;
    while let Some(c) = game.state.get_pending_choice().cloned() {
        _guard += 1;
        assert!(_guard < 8, "SUNNY DAY SONG: runaway prompt");
        match c {
            Choice::SelectCard { .. }
            | Choice::SelectAutoAbility { .. }
            | Choice::SelectTarget { .. } => game.select_indices(&[0]),
            other => panic!("unexpected SUNNY DAY SONG prompt: {other:?}"),
        }
    }

    let sunny_id = game.state.player1.live_card_zone.cards[0];
    let score_mod = game.state.mods.get_score_modifier(sunny_id);
    assert_eq!(score_mod, 0, "No score bonus with duplicate names");
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}


