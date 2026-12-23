//! `PL!S-PR-046-PR` ab#0 渡辺 曜 — ライブ成功時:
//!
//! ```text
//! {{ライブ成功時}}エールにより公開された相手のカードの中にライブカードがある場合、
//! カードを1枚引く。
//! ```
//!
//! The `location_condition revealed_cards card_type=live_card` shape is a family
//! (20 abilities carry it), and the revealed pool itself is heavily tested. What
//! THIS card pins down is the 「相手の」 scope: at LiveVictoryDetermination the
//! pool holds BOTH performers' yell reveals (nothing clears it between the two
//! performances - `clear_revealed_cards` runs only after LVD at phases.rs:313),
//! and each entry carries its performer's seat in `revealed_card_meta.owner`
//! (phases.rs:437-439). The OPPONENT's revealed live card satisfies the clause;
//! the player's own does not.
//!
//! This file previously asserted the opposite scope (「自分のカード」) from a
//! mis-quoted header. The parser dropped 相手 on the location-condition path and
//! the tests pinned the resulting engine behaviour; both are corrected now
//! (PR046-REVEAL-SCOPE-SELF in docs/FINDINGS.md).
//!
//! The trigger is fired directly (渡辺曜/WWD idiom) rather than through a real
//! live window, so no other card's LiveSuccess pollutes the deck delta.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::RevealType;

const SUBJECT: &str = "PL!S-PR-046-PR";
/// Non-live member - a revealed card that must NOT satisfy 「ライブカードがある」.
const MEMBER: &str = "PL!-sd1-010-SD";
/// Non-live energy card, for the same reason.
const ENERGY: &str = "LL-E-001-SD";
/// START:DASH!! - the live card type the clause looks for.
const LIVE: &str = "PL!-sd1-019-SD";

/// Reveal through the same door the performance phase uses
/// (phases.rs:437-439): `push_revealed_card` records `owner` = performer seat
/// alongside the id - the tag 「相手の」 scopes against.
fn reveal(game: &mut TestGame, seat: u8, cards: &[i16]) {
    for &cid in cards {
        game.state.push_revealed_card(cid, None, false, Some(seat), RevealType::Yell);
    }
}

fn setup(game: &mut TestGame) -> i16 {
    let filler = game.new_id(MEMBER);
    fill_decks(game, filler);
    let subject = game.id(SUBJECT);
    game.assert_card_identity(subject, SUBJECT);
    game.state.player1.stage.stage = [subject, -1, -1];
    subject
}

/// Fire the subject's ライブ成功時 directly and answer whatever it raises.
fn fire_live_success(game: &mut TestGame, subject: i16) {
    let card = game.db.get_card(subject).unwrap();
    let ability = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .unwrap_or_else(|| panic!("missing ライブ成功時 ability"));
    let ability_id = format!("{}_{}", card.card_no, ability.full_text);
    let card_no = card.card_no.to_string();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card_no),
        Some(subject),
        None,
        None,
    );
    game.state.activating_card = Some(subject);
    game.state.process_pending_auto_abilities(&pid);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

#[test]
fn opponents_revealed_live_card_draws_one_pl_s_pr_046_pr() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let subject = setup(&mut game);
    let revealed = [game.id(LIVE), game.id(MEMBER)];
    reveal(&mut game, 1, &revealed);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_success(&mut game, subject);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "相手の revealed にライブカードが1枚 → カードを1枚引く"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "…drawn to hand"
    );
}

#[test]
fn opponents_reveals_without_a_live_card_draw_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let subject = setup(&mut game);
    let revealed = [game.id(MEMBER), game.id(ENERGY)];
    reveal(&mut game, 1, &revealed);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_success(&mut game, subject);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "相手の revealed にライブカードがない → 引かない"
    );
    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
}

#[test]
fn only_the_players_own_revealed_live_card_does_not_count() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let subject = setup(&mut game);
    let own_reveals = [game.id(LIVE)];
    let opp_reveals = [game.id(MEMBER)];
    reveal(&mut game, 0, &own_reveals);
    reveal(&mut game, 1, &opp_reveals);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_success(&mut game, subject);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "「相手のカードの中に」 - 自分のエールで公開されたライブカードは数えない"
    );
    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
}
