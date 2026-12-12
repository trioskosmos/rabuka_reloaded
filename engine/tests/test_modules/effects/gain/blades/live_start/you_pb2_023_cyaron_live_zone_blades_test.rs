//! 渡辺 曜 `PL!S-pb2-023-N` ab#0 (ライブ開始時, idx 1038 — PBLS02 QA):
//! if a 『CYaRon！』 card is in your live card zone, gain 3 blades
//! until end of live.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-023-N";
const CY_LIVE: &str = "PL!S-bp6-022-L"; // CYaRon! live
const MUS_LIVE: &str = "PL!-sd1-020-SD";

fn setup_fire(game: &mut TestGame, live_no: Option<&str>) -> i16 {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    if let Some(no) = live_no {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player1.live_card_zone.cards.push(id);
    }
    fire_trigger(game, you, AbilityTrigger::LiveStart, "ライブ開始時");
    game.drain_choices_strict(&[], &[]);
    you
}

#[test]
fn you_pb2_023_cyaron_live_in_zone_gains_three_blades() {
    let mut game = TestGame::new(load_real_database());
    let you = setup_fire(&mut game, Some(CY_LIVE));
    let live_id = game.state.player1.live_card_zone.cards[0];
    game.assert_card_in_group(live_id, "CYaRon！", "seeded live is CYaRon!");
    assert_eq!(
        game.state.mods.get_blade_modifier(you),
        3,
        "『CYaRon！』 in live zone -> +3 blades until live end"
    );
}

#[test]
fn you_pb2_023_mus_live_only_gains_nothing() {
    let mut game = TestGame::new(load_real_database());
    let you = setup_fire(&mut game, Some(MUS_LIVE));
    assert_eq!(
        game.state.mods.get_blade_modifier(you),
        0,
        "μ's live does not satisfy the 『CYaRon！』 gate"
    );
}

#[test]
fn you_pb2_023_empty_live_zone_gains_nothing() {
    let mut game = TestGame::new(load_real_database());
    let you = setup_fire(&mut game, None);
    assert_eq!(
        game.state.mods.get_blade_modifier(you),
        0,
        "no live card in zone — no blades"
    );
}
