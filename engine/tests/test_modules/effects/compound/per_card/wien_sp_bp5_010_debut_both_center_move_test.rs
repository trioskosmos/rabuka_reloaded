//! ウィーン・マルガレーテ `PL!SP-bp5-010-R` ab#0 (登場, idx 254 —
//! Anniversary2026 QA): 「自分と相手は、自身のステージのセンターに
//! いるメンバーをポジションチェンジする」 — BOTH players
//! position-change their own center member (swap if occupied).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const WIEN: &str = "PL!SP-bp5-010-R"; // cost 13
const OWN_CENTER: &str = "PL!-sd1-001-SD";
const OWN_RIGHT: &str = "PL!-sd1-002-SD";
const OPP_CENTER: &str = "PL!-sd1-003-SD";
const OPP_LEFT: &str = "PL!-sd1-004-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Answer destination prompts in queue order ("left"/"right" labels).
fn answer_destinations(game: &mut TestGame, labels: &[&str]) {
    let mut queue: Vec<&str> = labels.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "both-center move chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { options, .. } => {
                let label = queue.first().copied().unwrap_or("");
                if !label.is_empty() {
                    queue.remove(0);
                }
                let idx = options
                    .as_ref()
                    .and_then(|opts| opts.iter().position(|o| o.contains(label)))
                    .unwrap_or(0);
                game.select_option(idx as i16);
            }
            Choice::SelectPosition { position, .. } => {
                let label = queue.first().copied().unwrap_or("");
                if !label.is_empty() {
                    queue.remove(0);
                }
                let parts: Vec<&str> = position.split(',').collect();
                let idx = parts.iter().position(|o| o.contains(label)).unwrap_or(0);
                game.select_option(idx as i16);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Wien debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn wien_debut_moves_both_centers_with_swaps() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);

    let wien = game.id(WIEN);
    game.assert_card_identity(wien, WIEN);
    let own_center = game.id(OWN_CENTER);
    let own_right = game.id(OWN_RIGHT);
    let opp_center = game.id(OPP_CENTER);
    let opp_left = game.id(OPP_LEFT);

    // Wien debuts at Right; own center/right occupants staged.
    game.add_to_stage(MemberArea::Center, own_center);
    game.add_to_stage(MemberArea::RightSide, own_right);
    game.state.player2.stage.stage = [opp_left, opp_center, -1];
    game.add_to_hand(wien);
    game.give_energy(25);

    game.play_to_stage(wien, MemberArea::LeftSide);
    // Prompt order (traced): OPONENT's center destination first
    // ("right" -> empty area), then OWN center destination ("left"
    // -> swaps with Wien, who debuted there).
    answer_destinations(&mut game, &["right", "left"]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide as usize],
        own_center,
        "own center member moved left, swapping with Wien"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        wien,
        "Wien swapped into center"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::RightSide as usize],
        own_right,
        "own right occupant untouched"
    );
    assert_eq!(
        game.state.player2.stage.stage[MemberArea::RightSide as usize],
        opp_center,
        "opponent center member moved right into the empty area"
    );
    assert_eq!(
        game.state.player2.stage.stage[MemberArea::Center as usize],
        -1,
        "opponent center vacated (no occupant to swap)"
    );
    assert_eq!(
        game.state.player2.stage.stage[MemberArea::LeftSide as usize],
        opp_left,
        "opponent left occupant untouched"
    );
}

#[test]
fn wien_debuted_at_center_moves_itself_when_opponent_center_empty() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);

    let wien = game.id(WIEN);
    game.assert_card_identity(wien, WIEN);
    // Opponent has NO center member: only Wien (debuted center) moves.
    game.state.player2.stage.stage = [game.id(FILLER), -1, game.id(FILLER)];
    game.add_to_hand(wien);
    game.give_energy(25);

    game.play_to_stage(wien, MemberArea::Center);
    answer_destinations(&mut game, &["right"]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::RightSide as usize],
        wien,
        "Wien debuted at center, then moved herself right"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        -1,
        "center vacated"
    );
    assert!(
        game.state.player2.stage.stage.iter().filter(|&&c| c != -1).count() == 2,
        "opponent members untouched (no center member to move)"
    );
}
