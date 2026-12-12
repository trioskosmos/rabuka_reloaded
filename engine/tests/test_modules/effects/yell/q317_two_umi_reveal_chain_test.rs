//! Q317 — two copies of 園田海未 `PL!-pb2-004-R` both trigger their
//! 「1枚につき1枚追加でエール」 自動. The SECOND copy's count must include the
//! score-icon μ's cards revealed by the FIRST copy's extra yells.
//!
//! Observable: deck shrink. Every extra yell draws `total_blade` cards off the
//! top, and the deck is seeded with score-icon μ's lives, so every card the
//! first copy reveals is itself a new unit for the second copy. The test never
//! hard-codes the blade count; it compares the two copies' draws against each
//! other, and a control with a non-qualifying deck proves the growth is due to
//! the score-icon reveals specifically.
//!
//! The two 自動s are fired ONE AT A TIME (each with its own
//! `process_pending_auto_abilities`) so the second copy is evaluated strictly
//! after the first has finished revealing — exactly the Q317 sequencing.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const UMI: &str = "PL!-pb2-004-R";
const FILLER: &str = "PL!-sd1-010-SD";
/// μ's (BiBi) live with the スコア icon — qualifies for the per-unit count.
const MUS_SCORE: &str = "PL!-bp4-026-L";
/// μ's live printing ドロー — right group, wrong icon (control deck).
const MUS_DRAW: &str = "PL!-bp6-023-L";

fn fire_umi(game: &mut TestGame, umi: i16) {
    let card = game.db.get_card(umi).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("\u{81ea}\u{52d5}"))
        .unwrap_or_else(|| panic!("{UMI} has no 自動 ability"));
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        game.state.player1.id.clone(),
        Some(card.card_no.to_string()),
        Some(umi),
        None,
        None,
    );
    game.state.process_pending_auto_abilities("p1");
    // A strict drain: any unexpected prompt fails rather than being skipped.
    game.drain_choices_strict(&[], &[]);
}

struct ChainResult {
    first_draws: usize,
    second_draws: usize,
    first_reveals_after: usize,
}

fn run_two_umi(deck_card: &str) -> ChainResult {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi1 = game.new_id(UMI);
    let umi2 = game.new_id(UMI);
    game.assert_card_identity(umi1, UMI);
    game.assert_card_identity(umi2, UMI);
    assert_ne!(umi1, umi2, "Q317 needs two DISTINCT card instances");
    // Both abilities are fired synthetically from distinct card IDs; they do
    // NOT need to be staged. Staging a single low-blade filler keeps
    // `total_blade` small, so the reveal pool never grows past the u8 cheer
    // tally while still giving each extra yell a nonzero draw.
    let filler = game.new_id(FILLER);
    game.state.player1.stage.stage = [filler, -1, -1];
    game.add_to_hand(umi1);
    game.add_to_hand(umi2);

    let seed = game.id(MUS_SCORE);
    // Deep enough that neither copy's draw can refresh from the waitroom —
    // a refresh would make the deck-shrink observable ambiguous.
    let deck = game.id(deck_card);
    for _ in 0..120 {
        game.state.player1.main_deck.cards.push(deck);
    }
    game.state.push_revealed_card(seed, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(seed, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.yell_occurred = true;
    game.state.current_phase = Phase::Main;

    let before = game.state.player1.main_deck.cards.len();
    fire_umi(&mut game, umi1);
    let after_first = game.state.player1.main_deck.cards.len();
    let first_reveals_after = game.state.revealed_cards.len();

    fire_umi(&mut game, umi2);
    let after_second = game.state.player1.main_deck.cards.len();

    ChainResult {
        first_draws: before - after_first,
        second_draws: after_first - after_second,
        first_reveals_after,
    }
}

/// Q317 — the first copy really performs extra yells and thereby grows the
/// reveal pool; otherwise the second-copy assertion would be vacuous.
#[test]
fn q317_first_copy_reveals_more_score_cards_than_it_was_given() {
    let r = run_two_umi(MUS_SCORE);
    assert!(r.first_draws > 0, "one qualifying reveal must perform an extra yell");
    assert!(
        r.first_reveals_after > 2,
        "the two seeded score cards must have produced MORE revealed score cards \
         ({} revealed after copy 1, 2 seeded) — otherwise copy 2 has nothing new \
         to count",
        r.first_reveals_after
    );
}

/// Q317 — copy 2's count INCLUDES the score cards revealed by copy 1, so it
/// performs strictly more yells than copy 1 did.
#[test]
fn q317_second_copy_counts_the_cards_the_first_copy_revealed() {
    let r = run_two_umi(MUS_SCORE);
    assert!(r.first_draws > 0, "precondition: copy 1 performed yells");
    assert!(
        r.second_draws > r.first_draws,
        "Q317: copy 2 sees the 2 original score cards PLUS the {} score cards \
         revealed by copy 1, so its yell count — and deck shrink — must exceed \
         copy 1's (first={}, second={})",
        r.first_reveals_after - 2,
        r.first_draws,
        r.second_draws
    );
}

/// Q317 control — when everything copy 1 reveals is a μ's ドロー-icon card
/// (wrong icon), copy 2 sees no NEW qualifying cards and performs the same
/// number of yells as copy 1. This proves the growth in the pin above comes
/// from the スコア filter, not from a generic "second ability draws more".
#[test]
fn q317_control_non_score_reveals_do_not_grow_the_second_count() {
    let r = run_two_umi(MUS_DRAW);
    assert!(r.first_draws > 0, "precondition: copy 1 performed yells");
    assert!(
        r.first_reveals_after > 2,
        "precondition: copy 1 revealed new cards (they just do not qualify)"
    );
    assert_eq!(
        r.second_draws, r.first_draws,
        "only the 2 seeded スコア cards qualify; the newly revealed ドロー-icon \
         cards contribute no extra unit to copy 2"
    );
}
