//! ホップ・ステップ・ワーイ！ `PL!S-pb2-039-L` ab#0 (ライブ成功時,
//! idx 1050 — PBLS02 QA): if 3 『Aqours』 members sharing one unit
//! name are on your stage, draw 1 card; if those members' names are
//! all different, also recover 1 『Aqours』 card from your waitroom.
//!
//! The second leg's condition used to degrade to ">=1 member on
//! stage" (diag-proven: same-name trio and no-trio stages both
//! recovered). It now parses as the same-unit group condition with
//! distinct=card_name, scored by distinct names in the bucket.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-039-L";
const CHIKA: &str = "PL!S-PR-013-PR"; // CYaRon!, 高海千歌
const YOU: &str = "PL!S-PR-017-PR"; // CYaRon!, 渡辺 曜
const RUBY: &str = "PL!S-PR-021-PR"; // CYaRon!, 黒澤ルビィ
const CHIKA_P: &str = "PL!S-pb2-010-P＋"; // CYaRon!, 高海千歌 (same name)
const CHIKA_PR: &str = "PL!S-PR-025-PR"; // CYaRon!, 高海千歌 (same name)
const DIA_AZ: &str = "PL!S-PR-016-PR"; // AZALEA
const WR_AQ: &str = "PL!S-PR-019-PR"; // Aqours waitroom card
const MUS: &str = "PL!-sd1-001-SD";

struct Outcome {
    drew_top: bool,
    recovered: bool,
    mus_recovered: bool,
}

/// Stage the trio, seed waitroom (Aqours card + μ's decoy), fire
/// LiveSuccess, answer the recover prompt by taking the Aqours card.
fn setup_fire(game: &mut TestGame, stage_nos: &[&str]) -> Outcome {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let areas = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];
    for (i, no) in stage_nos.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(areas[i], id);
    }
    let wr = game.new_id(WR_AQ);
    game.assert_card_identity(wr, WR_AQ);
    let mus = game.new_id(MUS);
    game.assert_card_identity(mus, MUS);
    game.state.player1.waitroom.cards.push(wr);
    game.state.player1.waitroom.cards.push(mus);
    let top = game.state.player1.main_deck.cards[0];

    fire_trigger(game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");

    let mut saw_prompt = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "hop-step chain did not terminate");
        saw_prompt = true;
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "discard" => {
                let wr_cards = game.state.player1.waitroom.cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&wi| wr_cards.get(wi) == Some(&wr))
                        .expect("Aqours waitroom card among recover options"),
                    None => wr_cards
                        .iter()
                        .position(|&c| c == wr)
                        .expect("Aqours card in waitroom"),
                };
                game.select_indices(&[pos]);
            }
            other => panic!("unexpected prompt in hop-step chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    // Prompt presence is incidental (a single candidate auto-takes);
    // the outcome asserts in each test pin the behaviour.
    let _ = saw_prompt;
    Outcome {
        drew_top: game.state.player1.hand.cards.contains(&top),
        recovered: game.state.player1.hand.cards.contains(&wr),
        mus_recovered: game.state.player1.hand.cards.contains(&mus),
    }
}

#[test]
fn hop_step_pb2_039_same_unit_distinct_names_draws_and_recovers() {
    let mut game = TestGame::new(load_real_database());
    // CYaRon! trio with three different names.
    let o = setup_fire(&mut game, &[CHIKA, YOU, RUBY]);
    assert!(o.drew_top, "same-unit trio -> draw 1");
    assert!(o.recovered, "distinct names -> recover Aqours waitroom card");
    assert!(!o.mus_recovered, "μ's decoy never offered");
}

#[test]
fn hop_step_pb2_039_same_name_trio_draws_without_recover() {
    let mut game = TestGame::new(load_real_database());
    // Three 高海千歌 prints: same unit, ONE distinct name.
    let o = setup_fire(&mut game, &[CHIKA, CHIKA_P, CHIKA_PR]);
    assert!(o.drew_top, "same-unit trio still draws");
    assert!(!o.recovered, "names not all different — no recover leg");
}

#[test]
fn hop_step_pb2_039_no_same_unit_trio_no_draw_no_recover() {
    let mut game = TestGame::new(load_real_database());
    // CYaRon! x2 + AZALEA: no unit reaches 3.
    let o = setup_fire(&mut game, &[CHIKA, YOU, DIA_AZ]);
    assert!(!o.drew_top, "no same-unit trio — no draw");
    assert!(!o.recovered, "and no recover leg");
}
