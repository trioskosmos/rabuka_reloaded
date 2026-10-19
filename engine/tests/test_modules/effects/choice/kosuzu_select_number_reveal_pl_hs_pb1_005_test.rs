//! 徒町 小鈴 `PL!HS-pb1-005-R` / `-P＋` (ライブ開始時) — 「数1つを選ぶ」.
//!
//! Text:
//!
//!   ライブ開始時 数1つを選ぶ。自分のデッキの一番上のカードを公開する。
//!   公開したカードがメンバーカードで、かつコストが選んだ数以上の場合、
//!   公開したカードを手札に加える。
//!   選んだ数以下の場合、ライブ終了時まで、ブレード×2を得る。
//!   (公開したカードがメンバーカード以外の場合、何も起こらない。)
//!
//! `select_number` is used by exactly one card, so this file is the only
//! behavioural coverage of the action at all: it drives the whole printed
//! clause end-to-end — the number prompt, the deck-top reveal, the
//! `cost >= N` branch that adds the member to hand, and the `cost <= N`
//! branch that grants the two blades for the turn.
//!
//! The two branches overlap on `cost == N` exactly as printed (`以上` and
//! `以下` are both inclusive), which is why the equality case is pinned
//! separately: it must take the card AND grant the blades.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const KOSUZU: &str = "PL!HS-pb1-005-R";
const KOSUZU_PLUS: &str = "PL!HS-pb1-005-P＋";
/// A plain member above the chosen number, one exactly on it, and one below.
/// All three print no ability of their own, so nothing else can move them or
/// grant a blade.
const MEMBER_ABOVE: &str = "PL!-bp3-016-N"; // cost 7
const MEMBER_EQUAL: &str = "PL!-pb1-021-N"; // cost 5
const MEMBER_BELOW: &str = "PL!-sd1-010-SD"; // cost 4
/// A ライブ card — not a member, so the parenthetical applies.
const LIVE: &str = "PL!-bp3-020-L";

/// The number chosen from the prompt (options are `1..=max_cost` then `67`;
/// `N - 1` is the zero-based index of `N`).
const N: usize = 5;

struct Outcome {
    /// The revealed card's instance id.
    top_id: i16,
    /// Whatever now sits on top of the deck (`top_id` unless it was moved).
    deck_top: i16,
    hand: Vec<i16>,
    blades: i16,
}

/// Fire 小鈴's ライブ開始時 with `top` on the deck, choosing `N`, and report the
/// observable result.
fn resolve(host: &str, top: &str) -> Outcome {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(MEMBER_BELOW);
    fill_decks(&mut game, filler);

    let top_id = game.id(top);
    game.assert_card_identity(top_id, top);
    put_on_deck_top(&mut game, 0, top_id);

    let kosuzu = game.id(host);
    game.assert_card_identity(kosuzu, host);
    game.state.player1.hand.cards.push(kosuzu);
    game.give_energy(40);
    game.play_to_stage(kosuzu, rabuka_engine::zones::MemberArea::Center);

    fire_trigger(&mut game, kosuzu, AbilityTrigger::LiveStart, "ライブ開始時");

    // The ability opens with 「数1つを選ぶ」.
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectTarget { target, options, .. } => {
            assert_eq!(target, "choice_string", "expected the number prompt");
            let opts = options.as_ref().expect("number prompt carries its options");
            assert_eq!(opts[N - 1], N.to_string(), "option {N} is {N}");
        }
        other => panic!("expected the number prompt, got {other:?}"),
    }
    game.select_option((N - 1) as i16);

    Outcome {
        top_id,
        deck_top: *game.state.player1.main_deck.cards.first().unwrap(),
        hand: game.state.player1.hand.cards.to_vec(),
        blades: game.state.mods.get_blade_modifier(kosuzu),
    }
}

/// `cost >= N`: the member leaves the deck and is added to hand, and the
/// blade branch (`cost <= N`) does NOT fire.
#[test]
fn a_member_at_or_above_the_chosen_number_goes_to_hand() {
    for host in [KOSUZU, KOSUZU_PLUS] {
        let out = resolve(host, MEMBER_ABOVE);
        assert!(
            out.hand.contains(&out.top_id),
            "{host}: cost 7 >= {N}, so the revealed member is added to hand"
        );
        assert_ne!(
            out.deck_top, out.top_id,
            "{host}: the card must not remain on top of the deck"
        );
        assert_eq!(
            out.blades, 0,
            "{host}: cost 7 is NOT <= {N}, so no blades are granted"
        );
    }
}

/// `cost < N`: the member is NOT added to hand; the blades are granted instead.
#[test]
fn a_member_below_the_chosen_number_stays_and_grants_blades() {
    for host in [KOSUZU, KOSUZU_PLUS] {
        let out = resolve(host, MEMBER_BELOW);
        assert_eq!(
            out.blades, 2,
            "{host}: cost 4 <= {N}, so ブレード×2 are granted"
        );
        assert_eq!(
            out.deck_top, out.top_id,
            "{host}: the revealed card stays on top of the deck"
        );
        assert!(
            !out.hand.contains(&out.top_id),
            "{host}: cost 4 is NOT >= {N}, so nothing is added to hand"
        );
    }
}

/// `cost == N`: the printed clauses are `以上` and `以下`, both inclusive, so
/// BOTH fire — the card is taken and the blades are granted.
#[test]
fn a_member_exactly_on_the_chosen_number_gets_both() {
    for host in [KOSUZU, KOSUZU_PLUS] {
        let out = resolve(host, MEMBER_EQUAL);
        assert!(
            out.hand.contains(&out.top_id),
            "{host}: cost 5 >= {N}, so the member is added to hand"
        );
        assert_eq!(
            out.blades, 2,
            "{host}: cost 5 <= {N}, so the blades are also granted"
        );
    }
}

/// The parenthetical: a non-member does nothing at all — no hand, no blades,
/// and the card stays on the deck.
#[test]
fn a_non_member_card_does_nothing() {
    for host in [KOSUZU, KOSUZU_PLUS] {
        let out = resolve(host, LIVE);
        assert!(
            !out.hand.contains(&out.top_id),
            "{host}: a ライブ revealed is not added to hand"
        );
        assert_eq!(
            out.blades, 0,
            "{host}: a non-member does nothing, so no blades"
        );
        assert_eq!(
            out.deck_top, out.top_id,
            "{host}: the revealed non-member stays on top of the deck"
        );
    }
}
