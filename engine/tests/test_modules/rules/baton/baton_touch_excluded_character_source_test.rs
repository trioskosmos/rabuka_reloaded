//! PL!HS-sd1-005-SD 徒町小鈴 —
//! 「登場 「徒町小鈴」以外の『蓮ノ空』のメンバーからバトンタッチして登場した
//! 場合、自分の控え室からライブカードを1枚手札に加える。」
//!
//! The parser has always emitted `exclude_characters` for this 「X」以外の…から
//! バトンタッチして登場した場合 shape, but `evaluate_baton_touch_condition` did
//! not read it — a baton touch FROM 徒町小鈴 still satisfied the clause. These
//! two tests pin both sides: the excluded source must NOT fire, a different
//! 『蓮ノ空』 source must.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KOSUZU: &str = "PL!HS-sd1-005-SD"; // 徒町小鈴, cost 13
const OTHER_REN: &str = "PL!HS-bp1-013-N"; // 夕霧綴理 — 『蓮ノ空』, not 徒町小鈴
const LIVE: &str = "PL!-bp8-019-L"; // a live card to recover from the waitroom
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Baton-touch 徒町小鈴 over `replaced_no` (both 『蓮ノ空』) and report whether
/// the waitroom live card ended up in hand.
fn kosuzu_baton_recovers_live(replaced_no: &str) -> bool {
    let mut game = setup();
    let replaced = game.id(replaced_no);
    game.state.player1.stage.stage[0] = replaced;
    let kosuzu = game.id(KOSUZU);
    game.state.player1.hand.cards.push(kosuzu);
    game.give_energy(20);
    let live = game.id(LIVE);
    game.state.player1.waitroom.cards.push(live);

    game.play_to_stage_baton(kosuzu, MemberArea::LeftSide);
    // The recovery is a single select from the waitroom when it fires; the
    // drain no-ops when nothing was offered, so no soft guard is needed.
    game.drain_choices_strict(&["SelectCard"], &[0]);

    game.state.player1.hand.cards.contains(&live)
}

#[test]
fn baton_from_another_ren_member_recovers_a_live_card() {
    let db = load_real_database();
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(
            &db,
            card_id(&db, OTHER_REN),
            Some("蓮ノ空"),
        ),
        "the replacement source must be a 『蓮ノ空』 member for the group filter"
    );
    assert!(
        kosuzu_baton_recovers_live(OTHER_REN),
        "a baton touch from a DIFFERENT 『蓮ノ空』 member satisfies the clause"
    );
}

#[test]
fn baton_from_the_excluded_character_does_not_recover_a_live_card() {
    assert!(
        !kosuzu_baton_recovers_live(KOSUZU),
        "「「徒町小鈴」以外の…からバトンタッチ」 — a baton touch FROM 徒町小鈴 must not fire"
    );
}
