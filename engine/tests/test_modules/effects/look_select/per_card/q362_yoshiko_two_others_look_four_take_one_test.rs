//! Q362 — 津島善子 `PL!S-pb2-015-P＋` (登場): per OTHER 『Guilty Kiss』
//! member on stage, look at 2. With TWO others the ruling settles the
//! processing: look at 4, take exactly 1 into hand (the take does not
//! scale per member), discard the rest.
//!
//! The scaled-take expectation from cycle134 (`yoshiko_pb2_015_…`) was
//! superseded by this ruling; that file now asserts the same outcome.
//! These legs pin the free choice within the 4-pool and the mixed-stage
//! count (μ's members do not scale the look).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOSHIKO: &str = "PL!S-pb2-015-P＋";
const RIKO: &str = "PL!S-PR-014-PR"; // Guilty Kiss
const MARI: &str = "PL!S-PR-020-PR"; // Guilty Kiss
const MUS_MEMBER: &str = "PL!-sd1-001-SD";
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    top: Vec<i16>,
}

/// Stage Yoshiko centre + `others` on the sides, seed 4 distinct deck-top
/// cards, fire Debut, and take `want` (by identity) from the looked pool.
/// Returns (staged, look option count).
fn setup_fire_take(
    game: &mut TestGame,
    others: &[&str],
    want_index: usize,
) -> (Staged, Option<usize>) {
    fill_decks_default(game);
    let yoshi = game.id(YOSHIKO);
    game.assert_card_identity(yoshi, YOSHIKO);
    game.add_to_stage(MemberArea::Center, yoshi);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(areas[i], id);
    }
    let mut top = Vec::new();
    for i in 0..4 {
        let id = game.new_id(FILLER);
        game.state.player1.main_deck.cards[i] = id;
        top.push(id);
    }
    let want = top[want_index];

    fire_trigger(game, yoshi, AbilityTrigger::Debut, "登場");
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "look chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                let looked = game.state.looked_at_cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&li| looked.get(li) == Some(&want))
                        .expect("want card must be among looked-at options"),
                    None => looked
                        .iter()
                        .position(|&c| c == want)
                        .expect("want card in looked pool"),
                };
                game.select_indices(&[pos]);
            }
            other => panic!("unexpected prompt in Yoshiko look chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (Staged { top }, options)
}

/// Q362 — with 2 others the pool is 4 cards and the single take is a free
/// pick within it (here: the LAST card, index 3); the other three are
/// discarded.
#[test]
fn q362_two_others_look_four_take_last_one() {
    let mut game = TestGame::new(load_real_database());
    let (s, options) = setup_fire_take(&mut game, &[RIKO, MARI], 3);

    assert_eq!(options, Some(4), "Q362: look at 4 with two other GK members");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q362: exactly one card taken"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.top[3]),
        "Q362: the freely chosen last looked card is taken"
    );
    for &id in &s.top[..3] {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "Q362: the other three looked cards are discarded"
        );
    }
}

/// Q362 counting leg — one GK other + one μ's other: only the GK member
/// scales the look (2), the μ's member contributes nothing.
#[test]
fn q362_one_gk_plus_mus_other_looks_two() {
    let mut game = TestGame::new(load_real_database());
    let decoy = game.new_id(MUS_MEMBER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("Guilty Kiss")
        ),
        "premise: the decoy is not Guilty Kiss"
    );
    let (s, options) = setup_fire_take(&mut game, &[RIKO, MUS_MEMBER], 1);

    assert_eq!(
        options,
        Some(2),
        "Q362: only the one GK other scales the look to 2"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q362: exactly one card taken"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.top[1]),
        "Q362: the chosen second card is taken"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.top[0]),
        "Q362: the unchosen looked card is discarded"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.top[2],
        "Q362: the third deck card was never reached"
    );
}
