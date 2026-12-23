//! PL!SP-bp4-013-N 唐 可可 (登場): 「このメンバーをポジションチェンジしてもよい。
//! このメンバーを今いるエリア以外のエリアに移動させる。そのエリアにメンバーが
//! いる場合、そのメンバーはこのメンバーがいたエリアに移動させる。」
//!
//! Pins the SWAP half (an occupied destination sends its member to the vacated
//! area) and the optional decline.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const ME: &str = "PL!SP-bp4-013-N";
const OTHER: &str = "PL!-sd1-010-SD";

/// Stage ME at center and OTHER at left, fire the debut, accept the optional
/// reposition into `destination` (or decline). Returns (game, me, other).
fn run(destination: Option<&str>) -> (TestGame, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    let other = game.new_id(OTHER);
    game.state.player1.stage.stage = [other, me, -1];

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 12, "runaway: {:?}", game.pending_choice_summary());
        match game.get_pending_choice() {
            rabuka_engine::ability::types::Choice::SelectTarget { target, .. }
                if target == "conditional_optional" =>
            {
                eprintln!("OPT PROMPT: {:?}", game.pending_choice_summary());
                game.select_choice_option(if destination.is_some() { 1 } else { 0 });
            }
            rabuka_engine::ability::types::Choice::SelectTarget { target, .. }
                if target == "position|destination" =>
            {
                let actions = game.generated_actions();
                let want = match destination {
                    Some(d) => d,
                    None => {
                        // Decline through the empty-selection path.
                        game.select_indices(&[]);
                        continue;
                    }
                };
                let idx = actions
                    .iter()
                    .position(|a| {
                        a.parameters
                            .as_ref()
                            .and_then(|p| p.stage_area.as_deref())
                            == Some(want)
                    })
                    .unwrap_or_else(|| panic!("destination {want} not offered"));
                game.select_generated(idx);
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    (game, me, other)
}

#[test]
fn moving_into_an_occupied_area_swaps_the_members() {
    let (game, me, other) = run(Some("left"));
    assert_eq!(
        game.state.player1.stage.stage[0], me,
        "ME moves into the chosen (left) area"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], other,
        "the member that was there moves to the area ME vacated (center)"
    );
}

#[test]
fn declining_leaves_everyone_in_place() {
    let (game, me, other) = run(None);
    assert_eq!(game.state.player1.stage.stage[0], other);
    assert_eq!(game.state.player1.stage.stage[1], me);
}
