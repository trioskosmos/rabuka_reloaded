/// ミア・テイラー PL!N-bp7-011-R＋ ab#1 (常時) — play-time cost reduction.
///
/// 常時：このカードをプレイする際、自分の控え室にあるすべてのメンバーカードをシャッフルし、
/// デッキの下に置いてもよい。そうしたとき、このカードのコストは２減る。
///
/// When playing ミア (base cost 13) the player is offered the optional play-time
/// choice. Accepting it shuffles all waitroom member cards to the deck bottom and
/// reduces ミア's cost by 2 (13 → 11); declining keeps the full cost.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const MIA: &str = "PL!N-bp7-011-R\u{ff0b}"; // ミア・テイラー, cost 13
const FILLER: &str = "PL!-sd1-010-SD"; // member card (μ's member)

fn setup(game: &mut TestGame, waitroom_members: usize) -> i16 {
    let mia = game.id(MIA);
    game.add_to_hand(mia);
    for _ in 0..waitroom_members {
        game.state.player1.waitroom.cards.push(game.id(FILLER));
    }
    game.give_energy(13);
    mia
}

/// Answer a pending play-time cost-reduction choice with `accept`.
fn answer_play_choice(game: &mut TestGame, accept: bool) -> bool {
    if !game.has_pending_choice() {
        return false;
    }
    if let Choice::SelectTarget { target, options, .. } = game.get_pending_choice() {
        if target == "play_time_cost_reduction" {
            let yes = options.as_ref().map(|o| o.len() > 1).unwrap_or(false) && accept;
            game.select_choice_option(if yes { 1 } else { 0 });
            return true;
        }
    }
    false
}

/// Accept the play-time reduction → ミア's cost drops 13 → 11, waitroom members
/// are shuffled to the deck bottom.
#[test]
fn shuffle_waitroom_members_play_discount_accept_reduces_cost_by_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = setup(&mut game, 2);

    game.play_to_stage(mia, MemberArea::Center);
    assert!(
        answer_play_choice(&mut game, true),
        "playing ミア with waitroom members must offer the play-time cost reduction choice"
    );

    // 13 - 2 = 11 energy paid → 2 remain.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "accepted: cost 13-2=11 paid, 2 energy remain (got {})",
        game.state.player1.energy_zone.active_count()
    );
    // The waitroom member cards were moved to the deck bottom.
    assert!(
        game.state.player1.waitroom.cards.is_empty(),
        "accepted: waitroom members are shuffled into the deck"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        2,
        "accepted: the 2 waitroom members moved to the deck bottom"
    );
}

/// Decline the play-time reduction → full cost 13 is paid, waitroom unchanged.
#[test]
fn shuffle_waitroom_members_play_discount_decline_pays_full_cost() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = setup(&mut game, 2);

    game.play_to_stage(mia, MemberArea::Center);
    assert!(
        answer_play_choice(&mut game, false),
        "playing ミア must offer the play-time cost reduction choice"
    );

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "declined: full cost 13 paid, 0 energy remain (got {})",
        game.state.player1.energy_zone.active_count()
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        2,
        "declined: waitroom members stay put"
    );
}

/// Without any member cards in the waitroom the shuffle/cost-reduction choice is
/// still offered (the ability is optional), but the reduction is available.
#[test]
/// Q309 / Q310 — the Pay/Skip gate is offered even with an empty 控え室, and
/// the whole play-time cost processing (including the shuffle) finishes before
/// the baton-touch replacement card is put into the 控え室.
fn shuffle_waitroom_members_play_discount_no_waitroom_members_still_offers_choice() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = setup(&mut game, 0);

    game.play_to_stage(mia, MemberArea::Center);
    // The choice is offered regardless; accept.
    assert!(
        answer_play_choice(&mut game, true),
        "the play-time choice should still be offered with an empty waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "accepted: cost reduced to 11 even with no waitroom members"
    );
}

/// A play-time reduction must not erase the baton-touch discount.
///
/// The reduction is answered through a paused-play prompt, and the resume used
/// to re-enter the play with `use_baton_touch: Some(false)`. ミア then paid
/// `13 - 2 = 11` even though she was arriving over a cost-9 member, which is
/// unpayable on the 6-energy board the arena hit
/// (`audit_10N6GG`: "Could not pay 11 energy (only 6 active energy available)").
/// Correct cost is `13 - 2 - 9 = 2`.
/// A cost-9 member with no ability of its own, so the energy delta below is
/// ミア's play cost and nothing else (宮下 愛 PL!N-bp5-005-AR, the member the
/// arena actually replaced, reactivates 2 energy on that baton touch).
const BIG: &str = "PL!N-bp1-018-N";

fn setup_baton(game: &mut TestGame, energy: usize) -> i16 {
    let mia = game.id(MIA);
    game.add_to_hand(mia);
    for _ in 0..2 {
        let filler = game.id(FILLER);
        game.state.player1.waitroom.cards.push(filler);
    }
    // Staged directly (no cost) so the only energy spent is ミア's play.
    let big = game.id(BIG);
    game.add_to_stage(MemberArea::Center, big);
    game.give_energy(energy);
    mia
}

#[test]
fn shuffle_waitroom_members_play_discount_keeps_baton_touch_accept() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = setup_baton(&mut game, 6);

    game.play_to_stage_baton(mia, MemberArea::Center);
    assert!(
        answer_play_choice(&mut game, true),
        "baton play of ミア must still offer the play-time cost reduction"
    );

    // 13 - 2 (reduction) - 9 (replaced member) = 2 paid → 4 remain.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "accepted baton play: cost 13-2-9=2 paid, 4 energy remain (got {})",
        game.state.player1.energy_zone.active_count()
    );
    assert!(
        game.state.player1.stage.get_area(MemberArea::Center) == Some(mia),
        "ミア must be the member standing in Center"
    );
}

#[test]
fn shuffle_waitroom_members_play_discount_keeps_baton_touch_decline() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = setup_baton(&mut game, 6);

    game.play_to_stage_baton(mia, MemberArea::Center);
    assert!(
        answer_play_choice(&mut game, false),
        "baton play of ミア must still offer the play-time cost reduction"
    );

    // Declined: 13 - 9 = 4 paid → 2 remain.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "declined baton play: cost 13-9=4 paid, 2 energy remain (got {})",
        game.state.player1.energy_zone.active_count()
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        3,
        "declined: the 2 waitroom members stay and the replaced member joins them"
    );
}
