//! 園田海未 `PL!-bp6-013-N` ab#0 (登場, idx 701):
//! if the total score of cards in your success live zone is 6+, recover
//! 1 『μ's』 live card from your waitroom to hand.
//!
//! Driven by real `play_to_stage` debuts (cycle 88); success-zone
//! fixtures are score-pinned before use (9 recovers, exactly 6
//! recovers, 5 and empty do not).

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const UMI: &str = "PL!-bp6-013-N"; // cost 9
const MUS_LIVE: &str = "PL!-sd1-020-SD"; // μ's live in the waitroom

fn setup(game: &mut TestGame, success_nos: &[&str]) -> (i16, i16) {
    fill_decks_default(game);
    let umi = game.id(UMI);
    game.assert_card_identity(umi, UMI);
    assert_eq!(
        game.db.get_card(umi).and_then(|c| c.cost),
        Some(9),
        "fixture: Umi printed cost 9"
    );
    game.add_to_hand(umi);
    game.give_energy(20);
    for no in success_nos {
        let live = game.id(no);
        let score = game.db.get_card(live).and_then(|c| c.score).unwrap_or(0);
        assert!(score > 0, "precondition: {no} is a scoring live (got {score})");
        game.state.player1.success_live_card_zone.cards.push(live);
    }
    let mus_live = game.id(MUS_LIVE);
    game.add_to_discard(mus_live);
    (umi, mus_live)
}

fn debut_and_recover(game: &mut TestGame, umi: i16, mus_live: i16) {
    game.play_to_stage(umi, MemberArea::Center);
    game.drain_auto_ability_choices();
    if game.pending_choice_type().as_deref() == Some("SelectCard") {
        game.select_waitroom_card_filtered(mus_live);
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn pl_bp6_013_n_success_score_nine_recovers_mus_live_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (umi, mus_live) = setup(&mut game, &["PL!S-pb1-023-L"]); // score 9

    debut_and_recover(&mut game, umi, mus_live);

    assert!(
        game.state.player1.hand.cards.contains(&mus_live),
        "score total >= 6 -> μ's live retrieved to hand"
    );
}

#[test]
fn pl_bp6_013_n_success_score_exactly_six_recovers_mus_live_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (umi, mus_live) = setup(&mut game, &["PL!-bp3-021-L"]); // score 6

    debut_and_recover(&mut game, umi, mus_live);

    assert!(
        game.state.player1.hand.cards.contains(&mus_live),
        "score total == 6 meets the >=6 bound -> μ's live retrieved"
    );
}

#[test]
fn pl_bp6_013_n_success_score_five_does_not_recover_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (umi, mus_live) = setup(&mut game, &["PL!-bp5-024-L"]); // score 5

    debut_and_recover(&mut game, umi, mus_live);

    assert!(
        !game.state.player1.hand.cards.contains(&mus_live),
        "score total 5 < 6 -> no retrieval"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&mus_live),
        "unrecovered live stays in the waitroom"
    );
}

#[test]
fn pl_bp6_013_n_empty_success_zone_does_not_recover_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (umi, mus_live) = setup(&mut game, &[]);

    debut_and_recover(&mut game, umi, mus_live);

    assert!(
        !game.state.player1.hand.cards.contains(&mus_live),
        "empty success zone -> no retrieval"
    );
}
