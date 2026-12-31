//! The yell is the most common 公開 in the game, and it was the one reveal path
//! recorded **without a source and without a log line**: `phases.rs` pushed every
//! revealed card with `source: None` and wrote nothing, while every other reveal
//! path (ability reveal, group reveal, hand reveal, cost reveal) both carried the
//! card that caused it and logged a `[[log_reveal_*]]` line.
//!
//! In the physical game a reveal is (a) shown to both players and (b) attributable
//! — a yell happens *because* a live is being performed, so the performed live is
//! its source. `GameState::reveal_cards` is now the single door for a 公開: it
//! pushes the cards with their meta AND writes the log line in one place, so a
//! reveal cannot be recorded without being shown, nor shown without a source.
//!
//! These tests drive a REAL live performance with abilityless cards, so nothing
//! but the yell machinery is in play.

use crate::helpers::*;
use rabuka_engine::game_state::{RevealType, RevealedCardMeta};

/// Abilityless member — filler for the stage and the deck.
const MEMBER: &str = "PL!-sd1-010-SD";
/// Abilityless live card.
const LIVE: &str = "PL!-sd1-020-SD";

/// Perform a full live for player 1 and return the game, the live card's id, and
/// the reveal snapshot taken **while the yell was happening**.
///
/// The snapshot is not a convenience: `revealed_cards` is cleared when the live
/// ends, so reading it after the walk reports "no reveals" for a yell that
/// happened. The yell's own record is what these tests are about, so it is
/// captured at the first step where it is non-empty and asserted on afterwards.
///
/// Mirrors `performance_snapshot_audit_test`'s driver: five passes reach
/// LiveCardSet, then two passes run the performance, and any prompt raised on the
/// way is either an arrange (answered with an empty selection) or a failure.
fn perform_live() -> (TestGame, i16, Vec<i16>, Vec<RevealedCardMeta>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let member = game.id(MEMBER);
    let live = game.id(LIVE);

    game.state.player1.main_deck.cards.clear();
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();
    game.state.player1.energy_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    game.state.player2.hand.cards.clear();

    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(member);
        game.state.player2.main_deck.cards.push(member);
    }
    game.state.player1.stage.stage = [-1, member, -1];
    game.state.player2.stage.stage = [-1, member, -1];

    for _ in 0..5 {
        game.pass();
    }
    // `set_live_card` moves the card OUT of hand, so it has to be there first.
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.pass(); // LiveCardSetFirstAttacker -> LiveCardSetSecondAttacker
    game.pass(); // LiveCardSetSecondAttacker -> FirstAttackerPerformance

    let mut revealed: Vec<i16> = Vec::new();
    let mut metas: Vec<RevealedCardMeta> = Vec::new();
    for _ in 0..20 {
        // Capture the reveal at the moment it exists — the list is cleared when
        // the live ends, so a post-walk read would see nothing.
        if revealed.is_empty() && !game.state.revealed_cards.is_empty() {
            revealed = game.state.revealed_cards.to_vec();
            metas = game.state.revealed_card_meta.to_vec();
        }
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && !game.has_pending_choice()
        {
            break;
        }
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            Some(other) => panic!(
                "unexpected prompt during a live with abilityless cards: {other:?}"
            ),
            None => {}
        }
        if !game.has_pending_choice() {
            game.pass();
        }
    }
    if revealed.is_empty() && !game.state.revealed_cards.is_empty() {
        revealed = game.state.revealed_cards.to_vec();
        metas = game.state.revealed_card_meta.to_vec();
    }

    (game, live, revealed, metas)
}

/// 「エールにより公開された」 cards are attributed to the live that caused the yell.
#[test]
fn the_yell_reveal_is_attributed_to_the_performed_live() {
    let (_game, live, revealed, metas) = perform_live();
    assert!(
        !revealed.is_empty(),
        "precondition: the yell must actually reveal cards, or the assertions below \
         are vacuous"
    );
    assert_eq!(
        revealed.len(),
        metas.len(),
        "revealed_cards and revealed_card_meta are read as parallel arrays"
    );
    for (index, &card_id) in revealed.iter().enumerate() {
        let meta = metas
            .get(index)
            .unwrap_or_else(|| panic!("revealed card #{index} ({card_id}) has no meta"));
        assert_eq!(
            meta.source,
            Some(live),
            "revealed card #{index} must be attributed to the performed live, not to \
             nothing — the display reads `source_card_id` to say what caused the reveal"
        );
        assert_eq!(
            meta.reveal_type,
            RevealType::Yell,
            "a yell reveal must be typed as a yell, so a consumer can tell it from an \
             ability reveal or a cost reveal"
        );
        assert_eq!(
            meta.owner,
            Some(0),
            "player 1 performed the live, so player 1 owns the reveal"
        );
        assert!(
            !meta.is_private,
            "a 公開 is shown to BOTH players; marking it private would hide the most \
             common reveal in the game from the opponent"
        );
    }
}

/// The reveal is also SHOWN: it writes a rule-log line, like every other reveal path.
#[test]
fn the_yell_reveal_appears_in_the_rule_log() {
    let (game, _, _, _) = perform_live();
    let log = game.state.rule_log.join("\n");
    assert!(
        log.contains("[[log_reveal:type=yell"),
        "the yell reveal must be shown in the rule log — every other reveal path \
         writes a [[log_reveal_*]] line, and the yell used to write none. Log was:\n{log}"
    );
}

/// Every revealed card keeps a meta entry, so card #n and meta #n stay aligned.
/// A desync here would silently re-attribute cards to the wrong owner or source.
#[test]
fn every_revealed_card_has_a_meta_entry() {
    let (_, _, revealed, metas) = perform_live();
    assert!(
        !revealed.is_empty(),
        "precondition: with no reveal recorded, the alignment check is vacuous"
    );
    assert_eq!(
        revealed.len(),
        metas.len(),
        "revealed_cards and revealed_card_meta are read as parallel arrays; a length \
         mismatch re-attributes every card after the gap"
    );
}

/// The differential trace must carry the same source attribution as the
/// in-memory metadata, otherwise C cannot implement source-scoped pruning.
#[test]
fn canonical_trace_carries_each_reveal_source() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.new_id(MEMBER);
    let source = game.new_id(LIVE);
    game.state.push_revealed_card(
        card,
        Some(source),
        false,
        Some(0),
        RevealType::Yell,
    );
    let lines = canonical_lines(&game);
    let rv = lines
        .iter()
        .find_map(|line| line.strip_prefix("RV "))
        .unwrap_or_else(|| panic!("revealed yell has no RV metadata line: {lines:?}"));
    let expected = format!("1:3:{source}");
    assert_eq!(rv, expected, "the yell source must survive trace serialization");
}
