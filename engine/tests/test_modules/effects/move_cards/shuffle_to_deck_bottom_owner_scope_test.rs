//! Owner-scope pins for the waitroom-shuffle-to-deck-bottom shape.
//!
//! The shuffle leg's `target` used to carry its DESTINATION zone word
//! ("deck") instead of a player. Seat-1 activators were unaffected
//! (resolve_target_player defaults unknown targets to player1), but a
//! seat-2 activator shuffled the OPPONENT's waitroom into the opponent's
//! deck. Parser now derives the printed subject (self / both); these
//! tests are the seat-distinguishing pins the seat-1-only coverage in
//! ver109_bp08_sections10_18_test.rs could not provide.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game
}

const NIGI_BP8: &str = "PL!HS-bp8-012-N"; // debut: own discard members → own deck bottom
const SUGARBEAT: &[&str] = &["PL!HS-bp1-012-N", "PL!HS-bp1-016-N", "PL!HS-bp5-009-N"];
const OTHER_MEMBER: &str = "PL!S-bp2-001-P"; // Aqours member, not 『スリーズブーケ』

/// Seat 2 plays 百生吟子 (PL!HS-bp8-012-N): HER OWN waitroom shuffles to
/// her own deck bottom; seat 1's waitroom is untouched. Pre-fix this
/// moved player1's cards (target "deck" defaulted to player1).
#[test]
fn seat2_debut_shuffles_own_waitroom_not_opponents() {
    let mut game = setup();
    let nigi = game.id(NIGI_BP8);
    game.assert_card_identity(nigi, NIGI_BP8);
    game.add_to_hand_for(Side::P2, nigi);
    game.give_energy_for(Side::P2, 10);

    // P2's waitroom: 3 『スリーズブーケ』 members (the printed threshold).
    let mut own_moved = Vec::new();
    for &no in SUGARBEAT {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player2.waitroom.cards.push(id);
        own_moved.push(id);
    }
    // P1's waitroom: 2 non-group members. If the effect resolved to
    // player1 these would move instead (and grant no hearts).
    let mut opp_stays = Vec::new();
    for _ in 0..2 {
        let id = game.new_id(OTHER_MEMBER);
        game.state.player1.waitroom.cards.push(id);
        opp_stays.push(id);
    }

    let played = game.try_play_to_stage_for(Side::P2, nigi, MemberArea::Center);
    assert!(played.is_ok(), "seat-2 debut play must succeed: {played:?}");

    for id in &own_moved {
        assert!(
            !game.state.player2.waitroom.cards.contains(id),
            "own member {id} left the discard"
        );
        assert!(
            game.state.player2.main_deck.cards.contains(id),
            "own member {id} is in the OWN deck after the shuffle-to-bottom"
        );
    }
    for id in &opp_stays {
        assert!(
            game.state.player1.waitroom.cards.contains(id),
            "opponent member {id} must stay in the opponent's discard"
        );
        assert!(
            !game.state.player1.main_deck.cards.contains(id),
            "opponent member {id} must not enter the opponent's deck"
        );
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(nigi, HeartColor::Heart04),
        2,
        "3 own 『スリーズブーケ』 members moved → heart04 x2 (pre-fix: 0, it moved p1's non-group cards)"
    );
}

/// 百生吟子 PL!HS-pb1-012-R debut: 「自分と相手はそれぞれ」— BOTH waitrooms'
/// member cards shuffle to their OWN deck bottoms; 20+ total moved
/// recovers a live card and grants blade.
#[test]
fn both_players_shuffle_their_own_waitrooms_to_own_deck_bottoms() {
    let mut game = setup();
    let nigi = game.id("PL!HS-pb1-012-R");
    game.assert_card_identity(nigi, "PL!HS-pb1-012-R");
    game.add_to_hand(nigi);
    game.give_energy(20); // PL!HS-pb1-012-R costs 13

    let mut p1_moved = Vec::new();
    for _ in 0..10 {
        let id = game.new_id(OTHER_MEMBER);
        game.state.player1.waitroom.cards.push(id);
        p1_moved.push(id);
    }
    // A live card in p1's waitroom: not a member, stays — then the
    // >=20 followup recovers exactly one live card to hand.
    let live_in_waitroom = game.new_id("PL!S-bp2-022-L");
    game.assert_card_identity(live_in_waitroom, "PL!S-bp2-022-L");
    game.state.player1.waitroom.cards.push(live_in_waitroom);

    let mut p2_moved = Vec::new();
    for _ in 0..10 {
        let id = game.new_id(OTHER_MEMBER);
        game.state.player2.waitroom.cards.push(id);
        p2_moved.push(id);
    }

    game.play_to_stage(nigi, MemberArea::Center);

    for id in &p1_moved {
        assert!(
            game.state.player1.main_deck.cards.contains(id) && !game.state.player1.waitroom.cards.contains(id),
            "p1 member {id} moved to p1's own deck bottom"
        );
    }
    for id in &p2_moved {
        assert!(
            game.state.player2.main_deck.cards.contains(id) && !game.state.player2.waitroom.cards.contains(id),
            "p2 member {id} moved to p2's own deck bottom"
        );
    }
    assert!(
        game.state.player1.hand.cards.contains(&live_in_waitroom),
        "20 moved → followup recovers the waitroom live card to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(nigi),
        2,
        "20 moved → the printed two blade until live end"
    );
}

/// 渡辺曜 PL!S-PR-029-PR 常時: 「自分か相手のステージにコスト13以上の
/// メンバーがいる場合」 blade x2. Seat-2 copy must read seat 1's stage
/// (either-side existence), and lose the grant when it leaves.
#[test]
fn either_side_cost13_member_grants_blade_to_seat2_copy() {
    let mut game = setup();
    let you = game.id("PL!S-PR-029-PR");
    game.assert_card_identity(you, "PL!S-PR-029-PR");
    let big = game.id("LL-bp1-001-R＋"); // cost 20 member
    game.assert_card_cost(big, 20);

    game.state.player2.stage.stage = [you, -1, -1];
    game.state.player1.stage.stage = [big, -1, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(you),
        2,
        "opponent-side cost>=13 member satisfies 「自分か相手の…場合」"
    );

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(you),
        0,
        "no cost>=13 member on either stage → no blade"
    );
}
