//! セラス `PL!HS-bp5-007-R` ab#1 常時 (idx 216):
//! 「自分のステージにこのメンバー以外の『Edel Note』のメンバーがいるかぎり、ブレード×2を得る。」
//!
//! Real staged evaluation with `recalculate_constants()` inline: another
//! Edel Note member staged grants exactly +2 blades; alone (self does not
//! count), with only a non-Edel-Note peer, or after the peer leaves,
//! grants 0.

use crate::helpers::*;

const CERAS: &str = "PL!HS-bp5-007-R";
const PEER: &str = "PL!HS-PR-022-PR"; // Edel Note member, cost 4
const NON_PEER: &str = "PL!-sd1-010-SD"; // μ's filler member

fn setup(game: &mut TestGame) -> (i16, i16) {
    fill_decks_default(game);
    let ceras = game.id(CERAS);
    game.assert_card_identity(ceras, CERAS);
    let peer = game.new_id(PEER);
    game.assert_card_in_group(peer, "Edel Note", "fixture peer");
    game.state.player1.stage.stage = [ceras, peer, -1];
    (ceras, peer)
}

#[test]
fn ceras_grants_two_blades_with_edelnote_peer_staged() {
    let mut game = TestGame::new(load_real_database());
    let (ceras, _peer) = setup(&mut game);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ceras),
        2,
        "another Edel Note member staged: +2 blades exactly"
    );
}

#[test]
fn ceras_alone_grants_no_blades_self_excluded() {
    let mut game = TestGame::new(load_real_database());
    let ceras = game.id(CERAS);
    game.assert_card_identity(ceras, CERAS);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [ceras, -1, -1];

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ceras),
        0,
        "「このメンバー以外」: Ceras herself does not satisfy the condition"
    );
}

#[test]
fn ceras_non_edelnote_peer_grants_no_blades() {
    let mut game = TestGame::new(load_real_database());
    let (ceras, peer) = setup(&mut game);
    let filler = game.new_id(NON_PEER);
    game.state.player1.stage.stage = [ceras, filler, -1];
    let _ = peer;

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ceras),
        0,
        "a non-Edel-Note peer does not unlock the grant"
    );
}

#[test]
fn ceras_blades_revoke_when_peer_leaves_stage() {
    let mut game = TestGame::new(load_real_database());
    let (ceras, peer) = setup(&mut game);

    game.state.recalculate_constants();
    assert_eq!(game.state.mods.get_blade_modifier(ceras), 2, "grant live with peer");

    game.state.player1.stage.stage = [ceras, -1, -1];
    game.state.player1.waitroom.cards.push(peer);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(ceras),
        0,
        "as_long_as: peer gone, grant revoked"
    );
}
