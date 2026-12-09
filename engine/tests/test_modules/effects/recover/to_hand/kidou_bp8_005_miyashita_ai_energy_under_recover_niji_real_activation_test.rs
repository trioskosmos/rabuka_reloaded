//! `PL!N-bp8-005-P` 宮下愛 ab#2 (起動, idx 123):
//!
//!   エネルギー置き場にあるエネルギー1枚をこのメンバーの下に置く：自分の控え室から
//!   『虹ヶ咲』のメンバーカード1枚を手札に加える。
//!
//! The baseline listed idx 123 as covered-but-undriven: the file that mentions
//! this card only pins the 常時 hand-cost increase, none drives the 起動 through
//! a real `ActionType::UseAbility`. These tests activate the staged member and
//! resolve the printed cost/effect chain.
//!
//! Load-bearing clauses pinned here:
//!   * the cost is a SEQUENCE — one energy is paid AND one is placed under this
//!     member (two energy leave the energy zone);
//!   * 「このメンバーの下に」 — the placed energy goes under the ACTIVATING member;
//!   * 『虹ヶ咲』 filters the recovery — an equally legal μ's member in the
//!     waitroom is never offered or taken;
//!   * 「1枚」 — exactly one member reaches the hand;
//!   * ターン1回 — the ability cannot be activated twice in one turn.
//!
//! @covers PL!N-bp8-005 trigger = 起動
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const AI: &str = "PL!N-bp8-005-P"; // 宮下愛, 虹ヶ咲, 起動 is ab#2
const ABILITY_INDEX: usize = 2;
const NIJI_A: &str = "PL!N-PR-008-PR"; // 近江彼方, 虹ヶ咲
const NIJI_B: &str = "PL!N-PR-014-PR"; // 虹ヶ咲, second eligible candidate
const MUS: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, μ's — must not be offered
const ENERGY: &str = "LL-E-001-SD";
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    ai: i16,
    niji_a: i16,
    niji_b: i16,
    mus: i16,
}

fn stage_ai() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let ai = game.new_id(AI);
    game.assert_card_identity(ai, AI);
    game.assert_card_in_group(ai, "虹ヶ咲", "activating member is 虹ヶ咲");
    game.state.player1.stage.stage = [ai, -1, -1];

    let niji_a = game.new_id(NIJI_A);
    let niji_b = game.new_id(NIJI_B);
    let mus = game.new_id(MUS);
    game.assert_card_in_group(niji_a, "虹ヶ咲", "eligible recovery");
    game.assert_card_in_group(niji_b, "虹ヶ咲", "second eligible recovery");
    game.assert_card_in_group(mus, "μ's", "must be filtered out");
    // μ's is seeded FIRST so a group-blind [0] pick would take the wrong card.
    game.state.player1.waitroom.cards.extend([mus, niji_a, niji_b]);

    // Energy to pay the E cost and to place under the member.
    game.give_energy(6);

    Fixture { game, ai, niji_a, niji_b, mus }
}

/// Resolve the cost/effect chain: the cost may raise a SelectCard for the energy
/// to place under the member; the effect raises a 控え室 recovery choice.
fn resolve_chain(game: &mut TestGame, pick: usize) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectCard { zone, .. } if zone == "energy" => {
                // The second half of the sequential cost: pick an energy card to
                // place under the member.
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                game.select_indices(&[pick]);
            }
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                game.select_option(1);
            }
            other => panic!("unexpected activation prompt: {other:?}"),
        }
    }
    assert!(
        !game.has_pending_choice(),
        "chain resolves completely. Got:\n{}",
        game.pending_choice_summary()
    );
}

fn under_ai(game: &TestGame, ai: i16) -> usize {
    game.state.player1
        .stage
        .get_under_cards(MemberArea::LeftSide)
        .iter()
        .chain(game.state.player1.stage.get_under_cards(MemberArea::Center).iter())
        .chain(game.state.player1.stage.get_under_cards(MemberArea::RightSide).iter())
        .filter(|&&id| id == ai || game.db.get_card(id).map(|c| c.is_energy()).unwrap_or(false))
        .count()
}

/// A real activation pays one energy, places one under the activating member,
/// and recovers exactly one 虹ヶ咲 member (never the μ's decoy).
#[test]
fn real_activation_places_energy_under_ai_and_recovers_one_niji_member() {
    let Fixture { mut game, ai, niji_a, niji_b, mus } = stage_ai();
    let active_before = game.state.player1.energy_zone.active_count();
    let cards_before = game.state.player1.energy_zone.cards.len();
    let under_before = under_ai(&game, ai);

    game.activate_ability_index(ai, ABILITY_INDEX);
    resolve_chain(&mut game, 0);

    // Sequential cost: E waits one energy (active -1, card stays) AND one
    // energy is moved OUT from the zone under the member (card leaves, active -1).
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        cards_before - 1,
        "the energy placed under the member leaves the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "one energy is waited by E and one active energy is moved under the member"
    );
    assert_eq!(
        under_ai(&game, ai),
        under_before + 1,
        "one energy was placed under the ACTIVATING member"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 1, "メンバーカードを1枚 — exactly one in hand");
    assert!(
        hand.contains(&niji_a) || hand.contains(&niji_b),
        "the recovered member is a 虹ヶ咲 member"
    );
    assert!(
        !hand.contains(&mus),
        "『虹ヶ咲』 — the μ's member is never taken, even though seeded first"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&mus),
        "the μ's decoy stays in the waitroom"
    );
}

/// ターン1回 — the same member cannot be activated a second time this turn.
#[test]
fn activation_is_once_per_turn() {
    let Fixture { mut game, ai, .. } = stage_ai();
    game.activate_ability_index(ai, ABILITY_INDEX);
    resolve_chain(&mut game, 0);

    let under_after_first = under_ai(&game, ai);
    let hand_after_first = game.state.player1.hand.cards.clone();
    let second = game.try_activate_ability_index(ai, ABILITY_INDEX);
    assert!(
        second.is_err(),
        "ターン1回 — the second activation must be refused outright, got {second:?}"
    );
    assert!(
        !game.has_pending_choice(),
        "a refused activation raises no prompt. Got:\n{}",
        game.pending_choice_summary()
    );
    assert_eq!(
        under_ai(&game, ai),
        under_after_first,
        "no second energy is placed under the member"
    );
    assert_eq!(
        game.state.player1.hand.cards, hand_after_first,
        "no second member is recovered — ターン1回"
    );
}
