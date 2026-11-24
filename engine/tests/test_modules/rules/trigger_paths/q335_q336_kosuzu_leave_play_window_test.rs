//! Q335/Q336 — 徒町小鈴 `PL!HS-bp8-005-R` ab#1 (自動):
//! 「自分のステージにほかの『DOLLCHESTRA』のメンバーがいないとき、
//!   このメンバーを控え室に置く。」
//!
//! Q335: 夕霧綴理 baton-touches to another DOLLCHESTRA member. The ruling
//! (answer はい) hinges on the transient window: old member leaves first,
//! new one lands second, and for that instant no OTHER DOLLCHESTRA member is
//! on stage, so 小鈴's 自動 fires.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KOSUZU: &str = "PL!HS-bp8-005-R";
const TSUZURI: &str = "PL!HS-bp1-013-N";
const TSUZURI_ARRIVER: &str = "PL!HS-bp2-004-R";

fn drain(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q335: runaway prompt");
        match choice {
            Choice::SelectTarget { .. } | Choice::SelectCard { .. } => {
                game.select_indices(&[]);
            }
            other => panic!("Q335/Q336: unexpected prompt: {other:?}"),
        }
    }
    game.state.process_pending_auto_abilities("p1");
}

#[test]
fn q335_baton_touch_of_last_other_dollchestra_sends_kosuzu_to_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(TSUZURI_ARRIVER);
    game.assert_card_identity(kosuzu, KOSUZU);
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.add_to_hand(arriver);
    game.give_energy(20);
    game.play_to_stage_baton(arriver, MemberArea::Center);
    drain(&mut game);
    assert!(!game.state.player1.stage.stage.contains(&tsuzuri), "premise: 綴理 left");
    assert!(game.state.player1.stage.stage.contains(&arriver), "premise: arriver landed");
    assert!(
        game.state.player1.waitroom.cards.contains(&kosuzu),
        "Q335: 小鈴 goes to the waiting room — the baton swap observes a moment \
         with no other DOLLCHESTRA member"
    );
}

// Q336 is NOT pinned here: deploying into an OCCUPIED area without a baton
// touch is not a reachable path in this engine — effect placements only offer
// empty slots ("stage is full, cannot place cards"). The ruling's premise
// (new member already on stage when the old one leaves) therefore cannot be
// staged behaviourally. Q335 (baton touch → window → 小鈴 leaves) and Q337
// (effect placement → no other DOLLCHESTRA → 小鈴 leaves) bracket the two
// reachable cases; Q336 remains an open engine capability gap.
