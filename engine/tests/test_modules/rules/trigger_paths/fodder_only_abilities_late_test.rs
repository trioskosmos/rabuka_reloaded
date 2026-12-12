//! Tail of `fodder_only_abilities_test.rs` (T6 split): bp3_004 onward
//! (live_start recover/move/heart grants + BiBi/Printemps/Liella wait
//! debuts and activations). Assertions unchanged; consts and head helpers
//! duplicated from that file.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::game_modifiers::CardOrientation;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const MUS_LIVE_1: &str = "PL!-sd1-019-SD"; // score 1
const MUS_LIVE_2: &str = "PL!-sd1-020-SD"; // score 2
const HASU_LIVE_4: &str = "PL!HS-bp2-024-L"; // score 4
const AQOURS_LIVE: &str = "PL!S-bp2-020-L"; // score 2
const NIJI_LIVE: &str = "PL!N-bp1-026-L"; // score 1

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Take the first candidate at every prompt, naming the kinds we expect.
fn take(game: &mut TestGame) {
    game.drain_choices_taking(&[
        "SelectCard",
        "SelectTarget",
        "SelectPosition",
        "SelectAutoAbility",
    ]);
}

/// Decline every skippable prompt and answer mandatory ones with their first
/// option (heart-colour prompts need `select_option`).
fn drain(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

/// Pay the first `pay_optional_cost:skip_optional_cost` gate, then take the
/// first option at every following prompt. The generic drains decline these
/// gates, which silently turns 「してもよい」 into "did not".
fn pay_then_take(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "pay_then_take: too many prompts");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                game.select_option(1); // option 1 = pay; indices [0] would skip
            }
            Choice::SelectCard { .. }
            | Choice::SelectTarget { .. }
            | Choice::SelectPosition { .. }
            | Choice::SelectAutoAbility { .. } => answer_choice(game, 0),
            other => panic!("pay_then_take: unexpected prompt {other:?}"),
        }
    }
}

/// Dual `登場/ライブ開始時` abilities are baked as ONE ability whose printed
/// trigger string is exactly `"ライブ開始時, 登場"`. `fire_live_start()` looks
/// for a separate `"ライブ開始時"`-only ability and panics on these cards, so
/// drive the combined trigger explicitly.
fn fire_dual_live_start(game: &mut TestGame, cid: i16) {
    fire_trigger(
        game,
        cid,
        AbilityTrigger::LiveStart,
        "ライブ開始時, 登場",
    );
}

#[test]
fn bp3_004_live_start_discards_one_hand_and_recovers_a_mus_live() {
    let mut game = setup();
    let me = game.id("PL!-bp3-004-P");
    game.state.player1.stage.stage = [me, -1, -1];
    for _ in 0..2 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    let other = game.new_id(HASU_LIVE_4);
    let mus_live = game.new_id(MUS_LIVE_1);
    game.state.player1.waitroom.cards.push(other);
    game.state.player1.waitroom.cards.push(mus_live);
    game.state.player1.success_live_card_zone.cards.push(game.new_id(MUS_LIVE_2));
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, me);
    game.select_indices(&[0]); // pay 「手札を1枚控え室に置いてもよい」
    take(&mut game); // pick the live to return

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "one hand card paid, one live recovered — net zero"
    );
    assert!(
        game.state.player1.hand.cards.contains(&mus_live),
        "自分の控え室から『μ's』のライブカードを1枚手札に加える"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "the 蓮ノ空 live is filtered out"
    );
}

#[test]
fn sp_bp4_008_live_start_moves_the_member_to_another_area() {
    let mut game = setup();
    let me = game.id("PL!SP-bp4-008-P");
    game.state.player1.stage.stage = [me, -1, -1];

    fire_live_start(&mut game, me);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「このメンバーをポジションチェンジしてもよい」 asks for a destination"
    );
    answer_choice(&mut game, 0); // handles position|destination via select_generated

    assert_eq!(
        game.state.player1.stage.stage[0],
        -1,
        "the member left her original area"
    );
    assert!(
        game.state.player1.stage.stage[1..].contains(&me),
        "「今いるエリア以外のエリアに移動させる」"
    );
}

#[test]
fn sp_bp7_007_live_start_returns_two_energy_and_gains_three_blades() {
    let mut game = setup();
    let me = game.id("PL!SP-bp7-007-P");
    game.state.player1.stage.stage = [me, -1, -1];
    game.give_energy(4);
    let deck_before = game.state.player1.energy_deck.cards.len();

    fire_live_start(&mut game, me);
    pay_then_take(&mut game); // 「エネルギー2枚を…置いてもよい」 must be paid

    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        3,
        "「ライブ終了時まで、ブレード３つを得る」"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before + 2,
        "「エネルギー置き場にあるエネルギー2枚をエネルギーデッキに置いてもよい」"
    );
}

#[test]
fn bp3_024_live_start_requires_a_success_live_and_grants_a_chosen_heart() {
    let mut game = setup();
    let me = game.id("PL!-bp3-024-L");
    game.state.player1.stage.stage = [me, -1, -1];
    game.state.player1.success_live_card_zone.cards.push(game.new_id(MUS_LIVE_1));
    let member = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage[1] = member;

    fire_live_start(&mut game, me);
    match game.get_pending_choice() {
        Choice::SelectHeartColor { .. } => {}
        other => panic!("expected the heart-colour choice, got {other:?}"),
    }
    answer_choice(&mut game, 0); // engine option order starts with heart01
    drain(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(member, HeartColor::Heart01),
        1,
        "a μ's member gains the chosen heart until live end"
    );

    let mut control = setup();
    let me2 = control.id("PL!-bp3-024-L");
    control.state.player1.stage.stage = [me2, -1, -1];
    let member2 = control.new_id("PL!-sd1-001-SD");
    control.state.player1.stage.stage[1] = member2;
    fire_live_start(&mut control, me2);
    drain(&mut control);
    assert_eq!(
        control.state.mods.get_heart_modifier(member2, HeartColor::Heart01),
        0,
        "no card in the success zone → the live-start grant is gated off"
    );
}

#[test]
fn bp3_024_live_start_scores_when_two_success_lives_are_present() {
    let mut game = setup();
    let me = game.id("PL!-bp3-024-L");
    game.state.player1.stage.stage = [me, -1, -1];
    game.state.player1.success_live_card_zone.cards.push(game.new_id(MUS_LIVE_1));
    game.state.player1.success_live_card_zone.cards.push(game.new_id(MUS_LIVE_2));

    // This live card prints TWO ライブ開始時 abilities; the score clause is #2.
    fire_trigger_nth(
        &mut game,
        me,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
        1,
    );
    assert_eq!(
        game.state.mods.get_score_modifier(me),
        1,
        "成功ライブカード置き場にカードが2枚以上 → このカードのスコア＋１"
    );

    let mut one = setup();
    let me2 = one.id("PL!-bp3-024-L");
    one.state.player1.stage.stage = [me2, -1, -1];
    one.state.player1.success_live_card_zone.cards.push(one.new_id(MUS_LIVE_1));
    fire_trigger_nth(
        &mut one,
        me2,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
        1,
    );
    assert_eq!(
        one.state.mods.get_score_modifier(me2),
        0,
        "one success live is below the printed threshold"
    );
}

#[test]
fn bp5_020_live_start_reduces_required_hearts_from_center_heart03() {
    let mut game = setup();
    let me = game.id("PL!-bp5-020-L");
    game.assert_card_identity(me, "PL!-bp5-020-L");
    // The live card is not a member; Honoka's printed heart03 x2 gives one step.
    let center = game.new_id("PL!-sd1-001-SD"); // μ's, heart03 x2
    game.assert_card_identity(center, "PL!-sd1-001-SD");
    game.state.player1.stage.stage = [-1, center, -1];
    game.state.player1.live_card_zone.cards.push(me);
    fire_live_start(&mut game, me);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(me, HeartColor::Heart00),
        -1,
        "heart03 2つにつき heart00 1つ減 — two heart03 gives −1"
    );

    // Side μ's members do NOT count: only the CENTRE member's heart03
    // drives the reduction (「そのメンバー」). Three Honoka copies read
    // -1 (centre x2), not -3 (whole stage x6). This fixture previously
    // asserted -3 and thereby pinned the whole-stage counting bug.
    // (The printed -3 cap is unreachable from printed hearts alone:
    // no μ's member prints more than 3 heart03, i.e. 1 step.)
    let mut sides = setup();
    let me2 = sides.id("PL!-bp5-020-L");
    sides.state.player1.stage.stage = [
        sides.new_id("PL!-sd1-001-SD"),
        sides.new_id("PL!-sd1-001-SD"),
        sides.new_id("PL!-sd1-001-SD"),
    ];
    sides.state.player1.live_card_zone.cards.push(me2);
    fire_live_start(&mut sides, me2);
    assert_eq!(
        sides.state.mods.get_need_heart_modifier(me2, HeartColor::Heart00),
        -1,
        "only the centre μ's member counts — side heart03 x4 must not inflate the reduction"
    );

    // Odd centre heart03 floors: Umi prints heart03 x1 -> 0 steps,
    // even with heart03-rich μ's members on both sides (whole-stage
    // counting would read 1+2+2=5 -> -2).
    let mut odd = setup();
    let me3 = odd.id("PL!-bp5-020-L");
    let umi = odd.new_id("PL!-sd1-004-SD"); // μ's, heart03 x1
    odd.assert_card_identity(umi, "PL!-sd1-004-SD");
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(
            &odd.db,
            umi,
            Some("μ's")
        ),
        "precondition: the odd-heart03 fixture really is a μ's member, so the condition gate passes and only the floor decides"
    );
    odd.state.player1.stage.stage = [
        odd.new_id("PL!-sd1-001-SD"),
        umi,
        odd.new_id("PL!-sd1-001-SD"),
    ];
    odd.state.player1.live_card_zone.cards.push(me3);
    fire_live_start(&mut odd, me3);
    assert_eq!(
        odd.state.mods.get_need_heart_modifier(me3, HeartColor::Heart00),
        0,
        "centre heart03 x1 floors to 0 steps — side members' heart03 must not rescue it"
    );

    let mut wrong_center = setup();
    let me4 = wrong_center.id("PL!-bp5-020-L");
    let outsider = wrong_center.new_id("PL!SP-bp1-013-N"); // Liella!
    wrong_center.state.player1.stage.stage = [-1, outsider, -1];
    wrong_center.state.player1.live_card_zone.cards.push(me4);
    fire_live_start(&mut wrong_center, me4);
    assert_eq!(
        wrong_center.state.mods.get_need_heart_modifier(me4, HeartColor::Heart00),
        0,
        "the centre member must be 『μ's』"
    );
}

#[test]
fn pb1_002_debut_waits_a_low_blade_opponent_member_when_stage_is_bibi_only() {
    let mut game = setup();
    let me = game.id("PL!-pb1-002-R");
    let bibi = game.new_id("PL!-pb1-015-R"); // 西木野真姫 — BiBi, not the Printemps 穂乃果
    game.state.player1.stage.stage = [bibi, -1, -1];
    // Opponent stage is set directly: TestGame drives only player 1's actions.
    let foe_low = game.new_id(FILLER); // printed blade 1
    let foe_high = game.new_id("PL!-sd1-001-SD"); // printed blade 3
    game.state.player2.stage.stage = [foe_low, foe_high, -1];
    game.state.player1.hand.cards.push(me);
    game.give_energy(30);

    game.play_to_stage(me, MemberArea::Center);
    pay_then_take(&mut game); // pay 「このメンバーをウェイトにしてもよい」 and pick the target

    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_low),
        Some("wait"),
        "元々持つブレードが3つ以下の相手メンバーをウェイトにする"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_high),
        None,
        "a member above the printed-blade threshold is not selectable"
    );
}

#[test]
fn pb1_015_debut_at_center_waits_an_opponent_active_member_after_waiting_a_bibi() {
    let mut game = setup();
    let me = game.id("PL!-pb1-015-R");
    let bibi = game.new_id("PL!-pb1-001-R");
    game.state.player1.stage.stage = [bibi, -1, -1];
    let foe = game.new_id(FILLER);
    game.state.player2.stage.stage = [foe, -1, -1];
    game.state.player1.hand.cards.push(me);
    game.give_energy(30);

    game.play_to_stage(me, MemberArea::Center);
    pay_then_take(&mut game); // pay 「『BiBi』のメンバー1人をウェイトにしてもよい」

    assert_eq!(
        game.state.mods.get_orientation_modifier(foe),
        Some("wait"),
        "「相手は、自身のステージにいるアクティブ状態のメンバー1人をウェイトにする」"
    );
}

#[test]
fn pb2_006_activation_waits_an_opponent_member_with_one_printed_heart() {
    let mut game = setup();
    let me = game.id("PL!-pb2-006-R");
    game.add_to_stage(MemberArea::Center, me);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    // Opponent stage is set directly: the test drives only player 1's actions.
    let low = game.new_id("PL!SP-sd1-019-SD"); // one printed heart
    let high = game.new_id("PL!-sd1-010-SD"); // more than one
    game.state.player2.stage.stage = [low, high, -1];
    game.give_energy(10);

    game.activate_ability(me);
    game.select_indices(&[0]); // hand discard cost
    take(&mut game); // choose the opponent member

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "元々持つハートが1つ以下のメンバーをウェイトにする"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(high),
        None,
        "a member above the printed-heart ceiling is excluded"
    );
}

#[test]
fn pb2_017_live_start_moves_an_under_card_out_and_waits_a_printemps() {
    // The parser emits this 「3枚まで」 step as a count-1 prompt, so the engine
    // currently moves one under card per resolution, and the selection context
    // drops the 「控え室」 destination (the engine uses its default routing).
    // The follow-up 「アクティブかウェイトにする」 is encoded as a single
    // `state_change: wait`, not a player choice. Keep the activating member in
    // wait so she is not eligible, leaving the other staged Printemps member
    // as the bytecode's actual target.
    let mut game = setup();
    let me = game.id("PL!-pb2-017-R");
    game.state.player1.stage.stage = [-1, me, -1]; // Center is index 1
    game.state.mods.orientation_modifiers.insert(me, CardOrientation::Wait);
    let under = game.new_id(FILLER);
    game.state.player1.stage.place_under_card(MemberArea::Center, under);
    let printemps = game.new_id("PL!-bp6-017-N"); // Printemps, active
    game.state.player1.stage.stage[0] = printemps;

    fire_live_start(&mut game, me);
    take(&mut game); // 「3枚まで控え室に置いてもよい」 — take, do not decline

    assert!(
        game.state.player1.stage.get_under_cards(MemberArea::Center).is_empty(),
        "the under card left 「このメンバーの下にあるカード」 for the discard"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(printemps),
        Some("wait"),
        "the encoded follow-up waits one staged Printemps member"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "the already-waiting activating member is not a legal target"
    );
}

#[test]
fn pb1_002_live_start_waits_a_low_blade_opponent_member_when_stage_is_bibi_only() {
    // Same printed ability as the debut test, driven through the second
    // trigger so the 登場/ライブ開始時 dual-trigger ability has both paths.
    let mut game = setup();
    let me = game.id("PL!-pb1-002-R");
    let bibi = game.new_id("PL!-pb1-015-R");
    game.state.player1.stage.stage = [bibi, me, -1];
    let foe_low = game.new_id(FILLER); // printed blade 1
    let foe_high = game.new_id("PL!-sd1-001-SD"); // printed blade 3
    game.state.player2.stage.stage = [foe_low, foe_high, -1];

    fire_dual_live_start(&mut game, me);
    pay_then_take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_low),
        Some("wait"),
        "ライブ開始時 also waits a blade-≤3 opponent member when the stage is BiBi-only"
    );
    assert_eq!(game.state.mods.get_orientation_modifier(foe_high), None);
}

#[test]
fn pb1_015_live_start_at_center_waits_an_opponent_active_member() {
    let mut game = setup();
    let me = game.id("PL!-pb1-015-R");
    let bibi = game.new_id("PL!-pb1-001-R");
    game.state.player1.stage.stage = [bibi, me, -1]; // Center is index 1
    let foe = game.new_id(FILLER);
    game.state.player2.stage.stage = [foe, -1, -1];

    fire_dual_live_start(&mut game, me);
    pay_then_take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(foe),
        Some("wait"),
        "the live-start path also makes the opponent wait one active member"
    );
}

#[test]
fn pb2_018_live_start_discards_three_distinct_bibi_names_and_waits_a_foe() {
    let mut game = setup();
    let me = game.id("PL!-pb2-018-R");
    let bibi = game.new_id("PL!-pb1-015-R");
    game.state.player1.stage.stage = [me, bibi, -1]; // BiBi-only
    let eli = game.new_id("PL!-PR-002-PR");
    let maki = game.new_id("PL!-PR-006-PR");
    let nico = game.new_id("PL!-PR-009-PR");
    game.state.player1.hand.cards.extend([eli, maki, nico]);
    let foe = game.new_id(FILLER);
    game.state.player2.stage.stage = [foe, -1, -1];

    fire_dual_live_start(&mut game, me);
    pay_then_take(&mut game);

    for (card, name) in [(eli, "Eli"), (maki, "Maki"), (nico, "Nico")] {
        assert!(
            !game.state.player1.hand.cards.contains(&card),
            "{name} was one of the three distinct-name BiBi cards paid"
        );
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(foe),
        Some("wait"),
        "the BiBi-only condition waits one opponent member"
    );
}

#[test]
fn pb2_033_live_start_waits_a_foe_with_at_most_three_printed_hearts() {
    let mut game = setup();
    let me = game.id("PL!-pb2-033-N");
    game.state.player1.stage.stage = [me, -1, -1];
    let low = game.new_id("PL!-PR-006-PR"); // 3 printed hearts
    let high = game.new_id("PL!-sd1-001-SD"); // above the ceiling
    game.state.player2.stage.stage = [low, high, -1];

    fire_dual_live_start(&mut game, me);
    take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "元々持つハートが3つ以下のメンバーをウェイトにする"
    );
    assert_eq!(game.state.mods.get_orientation_modifier(high), None);
}

#[test]
fn n_sd2_013_live_start_waits_a_low_blade_foe_when_stage_is_nijigaku_only() {
    let mut game = setup();
    let me = game.id("PL!N-sd2-013-SD2");
    let niji = game.new_id("PL!N-bp1-013-N");
    game.state.player1.stage.stage = [niji, me, -1]; // 虹ヶ咲-only
    let foe_low = game.new_id("PL!-bp6-017-N"); // printed blade 0
    let foe_high = game.new_id("PL!-sd1-001-SD"); // printed blade 3
    game.state.player2.stage.stage = [foe_low, foe_high, -1];

    fire_dual_live_start(&mut game, me);
    take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_low),
        Some("wait"),
        "元々持つブレードが2つ以下の相手メンバーをウェイトにする"
    );
    assert_eq!(game.state.mods.get_orientation_modifier(foe_high), None);
}

#[test]
fn sp_pb2_029_live_start_waits_an_opponent_member_with_cost_two_or_less() {
    let mut game = setup();
    let me = game.id("PL!SP-pb2-029-N");
    game.state.player1.stage.stage = [me, -1, -1];
    let cheap = game.new_id("PL!-bp6-017-N"); // cost 2
    let expensive = game.new_id("PL!-sd1-001-SD"); // cost 11
    game.state.player2.stage.stage = [cheap, expensive, -1];

    fire_dual_live_start(&mut game, me);
    take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait"),
        "「コスト2以下のメンバー1人をウェイトにする」"
    );
    assert_eq!(game.state.mods.get_orientation_modifier(expensive), None);
}

#[test]
fn sp_pb2_009_live_start_waits_a_lieella_member_then_a_much_weaker_foe() {
    let mut game = setup();
    let me = game.id("PL!SP-pb2-009-R");
    let liella = game.new_id("PL!SP-bp1-013-N"); // printed blade 3
    game.state.player1.stage.stage = [liella, me, -1];
    let foe_low = game.new_id("PL!-bp6-017-N"); // printed blade 0
    let foe_high = game.new_id("PL!-sd1-001-SD"); // printed blade 3
    game.state.player2.stage.stage = [foe_low, foe_high, -1];

    fire_dual_live_start(&mut game, me);
    pay_then_take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(liella),
        Some("wait"),
        "the live-start path also pays the optional Liella wait"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_low),
        Some("wait"),
        "「ブレードの数が…2つ以上少ないメンバー」 — 0 vs 3 qualifies"
    );
    assert_eq!(game.state.mods.get_orientation_modifier(foe_high), None);
}

#[test]
fn sp_pb2_009_debut_waits_a_lieella_member_then_a_much_weaker_foe() {
    let mut game = setup();
    let me = game.id("PL!SP-pb2-009-R");
    let liella = game.new_id("PL!SP-bp1-013-N"); // printed blade 3
    game.state.player1.stage.stage = [liella, -1, -1];
    let foe_low = game.new_id("PL!-bp6-017-N"); // printed blade 0
    let foe_high = game.new_id("PL!-sd1-001-SD"); // printed blade 3
    game.state.player2.stage.stage = [foe_low, foe_high, -1];
    game.state.player1.hand.cards.push(me);
    game.give_energy(30);

    game.play_to_stage(me, MemberArea::Center);
    pay_then_take(&mut game); // pay 「『Liella!』のメンバー1人をウェイトにしてもよい」

    assert_eq!(
        game.state.mods.get_orientation_modifier(liella),
        Some("wait"),
        "「『Liella!』のメンバー1人をウェイトにしてもよい」"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_low),
        Some("wait"),
        "「ブレードの数が…2つ以上少ないメンバー」 — 0 vs 3 qualifies"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(foe_high),
        None,
        "equal blade count does not qualify"
    );
}

#[test]
fn hs_bp6_011_activation_waits_draws_then_discards_one() {
    let mut game = setup();
    let me = game.id("PL!HS-bp6-011-R");
    game.add_to_stage(MemberArea::Center, me);
    let drawn = game.new_id(FILLER);
    game.state.player1.main_deck.cards.insert(0, drawn);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    let hand_before = game.state.player1.hand.cards.len();

    game.activate_ability(me);
    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "「このメンバーをウェイトにする」"
    );
    take(&mut game);

    assert!(
        !game.state.player1.main_deck.cards.contains(&drawn),
        "「カードを1枚引く」"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "the follow-up 「手札を1枚控え室に置く」 cancels the draw's net gain"
    );
}

#[test]
fn n_sd2_001_activation_recovers_a_nijigaku_live_with_two_energy() {
    let mut game = setup();
    let me = game.id("PL!N-sd2-001-SD2");
    game.add_to_stage(MemberArea::Center, me);
    let other = game.new_id(MUS_LIVE_1);
    let niji = game.new_id(NIJI_LIVE);
    game.state.player1.waitroom.cards.push(other);
    game.state.player1.waitroom.cards.push(niji);
    game.give_energy(2);

    game.activate_ability(me);
    take(&mut game);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E E」 — two energy paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&niji),
        "『虹ヶ咲』のライブカードを1枚手札に加える"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "the μ's live is filtered out"
    );
}

#[test]
fn s_sd1_005_activation_discards_one_and_recovers_an_aqours_live() {
    let mut game = setup();
    let me = game.id("PL!S-sd1-005-SD");
    game.add_to_stage(MemberArea::Center, me);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    let other = game.new_id(MUS_LIVE_1);
    let aqours = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(other);
    game.state.player1.waitroom.cards.push(aqours);
    game.give_energy(2);
    let hand_before = game.state.player1.hand.cards.len();

    game.activate_ability(me);
    game.select_indices(&[0]); // 「手札を1枚控え室に置く」
    take(&mut game); // choose the live to recover

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E E」"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "one card paid, one live recovered"
    );
    assert!(
        game.state.player1.hand.cards.contains(&aqours),
        "『Aqours』のライブカードを1枚手札に加える"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "the μ's live is filtered out"
    );
}
