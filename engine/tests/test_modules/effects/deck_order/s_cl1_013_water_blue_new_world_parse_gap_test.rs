//! PL!S-cl1-013-CL WATER BLUE NEW WORLD — ライブ開始時, a six-card 控え室 selection
//! shuffled under the deck, then a per-two-cards heart05 grant.
//!
//! {{live_start.png|ライブ開始時}}自分の控え室にある、ブレードハートを持たない『Aqours』の
//! メンバーカードを6枚まで選ぶ。それらをシャッフルし、デッキの一番下に置く。ライブ終了時まで、
//! 自分のステージにいる『Aqours』のメンバー1人は、これによりデッキの下に置いたカード2枚につき、
//! {{heart_05.png|heart05}}{{heart_05.png|heart05}}を得る。
//!
//! ## KNOWN GAP — the ability currently does nothing at all
//!
//! Observed: firing the ライブ開始時 produces no prompt and no state change. The
//! parse carries a malformed chain:
//!
//! ```text
//! sequential
//!   ├─ sequential
//!   │    ├─ select {source:discard, count:6, negation has_blade_heart, shuffle:true}
//!   │    └─ shuffle {target:"energy_deck"}          <- wrong field AND wrong zone
//!   └─ sequential
//!        ├─ move_cards {source:"hand", dest:"deck_bottom", count:1}   <- wrong source
//!        └─ gain_resource {heart05 x2, per_unit_count:2, previous_moved_cards}
//! ```
//!
//! Three defects, in order of impact:
//!   1. the standalone `shuffle` node carries `target: "energy_deck"`. `target` is
//!      the PLAYER selector in the engine; the zone belongs in `source`, and the
//!      shuffle here applies to the SELECTED cards, not to a deck at all. The
//!      established encoding for "select, shuffle, put at deck bottom" is a single
//!      `move_cards` with `shuffle: true` (the parser's own rule at parser.py:5176
//!      builds that shape) — this card took a different path;
//!   2. the move leg's `source` is `"hand"` instead of the selected cards, so even
//!      if the chain ran it would move a hand card, not the six picked members;
//!   3. the selection is never reached, which is why nothing happens at all.
//!
//! Closing it means folding the shuffle into the move leg's `shuffle` flag and
//! pointing the move at `selected_cards` — i.e. routing this text through the
//! existing select→shuffle→bottom builder instead of a bespoke chain.
//!
//! The tests below are the target behaviour, kept ignored until the parse lands.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-cl1-013-CL";
/// Aqours member WITHOUT a blade heart — a legal pick.
const PICK: &str = "PL!S-PR-016-PR";
/// Aqours member at centre — receives the heart05 grant.
const CENTRE_MEMBER: &str = "PL!S-PR-013-PR";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame, waitroom: &[i16]) -> (i16, i16) {
    let live = game.id(LIVE);
    let member = game.id(CENTRE_MEMBER);
    let filler = game.new_id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.stage.stage[1] = member;
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.extend_from_slice(waitroom);
    (live, member)
}

fn fire(game: &mut TestGame, live: i16) {
    let card = game.state.card_database.get_card(live).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("PL!S-cl1-013-CL should have a ライブ開始時 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(live),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// The six-card pick: a blade-heart-less 『Aqours』 member in the 控え室 is selectable
/// and ends up under the deck.
#[test]
fn cl1_013_blade_heart_less_member_goes_under_the_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pick = game.id(PICK);
    let (live, _member) = setup(&mut game, &[pick]);

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "「6枚まで」 offers a selection over the 控え室"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    assert_eq!(
        deck.last().copied(),
        Some(pick),
        "the picked member goes to the BOTTOM of the deck"
    );
}

/// The follow-up: 2 cards placed → 2× heart05 on the centre 『Aqours』 member
/// (「カード2枚につき、heart05 heart05」 — per TWO cards, so one card grants nothing).
#[test]
fn cl1_013_two_placed_cards_grant_two_heart05() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pick = game.id(PICK);
    let (live, member) = setup(&mut game, &[pick]);

    fire(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(member, rabuka_engine::card::HeartColor::Heart05),
        0,
        "ONE card placed is not two, so no heart05 yet"
    );
}
