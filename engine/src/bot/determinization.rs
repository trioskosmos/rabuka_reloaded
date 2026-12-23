use crate::core::constants::CountCast;
use crate::Arc;
use crate::HashMap;

use crate::card::CardDatabase;
use crate::game_state::GameState;
use crate::player::Player;

use super::observation::{PlayerView, PublicObservation};

pub struct DeterminizationSampler {
    card_database: Arc<CardDatabase>,
    /// Precomputed sorted `(card_no, count)` base pools (S5): built
    /// once here instead of per `sample()` — identical content and
    /// order to the per-sample HashMap rebuild (sorted by card_no),
    /// so sampled worlds stay bit-identical for a given RNG stream.
    /// Opponent: `Some(list)` = tournament open-lists mode (actual
    /// deck); fair mode precomputes the anonymous all-non-energy
    /// pool (×4 copies) the same way.
    /// `(card_no, resolved instance id or -1, count)` (S5 step 2):
    /// ids resolved once here via `card_no_to_id` — the exact values
    /// per-sample lookups used to produce, so sampled worlds stay
    /// bit-identical (same remaining order, same shuffle draws).
    our_counts: Vec<(String, i16, usize)>,
    opp_counts: Vec<(String, i16, usize)>,
    /// First entry of each source list, for deck padding — kept
    /// separately because sorted-counts order ≠ list order.
    our_first: Option<String>,
    opp_first: Option<String>,
    /// Resolved pad ids for the first entries above (`None` = the
    /// first entry does not resolve — the pad loop breaks, exactly
    /// as the per-sample lookup failure did).
    our_first_id: Option<i16>,
    opp_first_id: Option<i16>,
    /// Resolved id of the smallest non-energy card_no (fair-mode
    /// pad), computed once.
    fallback_id: Option<i16>,
    energy_ids: Vec<i16>,
}

fn count_pool(list: &[String]) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::default();
    for cn in list {
        *counts.entry(cn.clone()).or_insert(0) += 1;
    }
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn resolve_counts(
    card_database: &CardDatabase,
    counts: Vec<(String, usize)>,
) -> Vec<(String, i16, usize)> {
    counts
        .into_iter()
        .map(|(cn, total)| {
            let id = card_database.card_no_to_id.get(&cn).copied().unwrap_or(-1);
            (cn, id, total)
        })
        .collect()
}

fn fair_counts(card_database: &CardDatabase) -> Vec<(String, usize)> {
    const MAX_COPIES: usize = 4;
    let mut counts: HashMap<String, usize> = HashMap::default();
    for card in card_database.iter_cards().map(|(_, card)| card) {
        if matches!(card.card_type, crate::card::CardType::Energy) {
            continue;
        }
        let entry = counts.entry(card.card_no.to_string()).or_insert(0);
        if *entry < MAX_COPIES {
            *entry += 1;
        }
    }
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

impl DeterminizationSampler {
    pub fn new(
        card_database: Arc<CardDatabase>,
        our_card_numbers: &[String],
        opp_card_numbers: &[String],
    ) -> Self {
        Self::with_policy(
            card_database,
            our_card_numbers,
            Some(opp_card_numbers),
        )
    }

    /// Fair sampler: does not use the opponent's deck list.
    pub fn new_fair(card_database: Arc<CardDatabase>, our_card_numbers: &[String]) -> Self {
        Self::with_policy(card_database, our_card_numbers, None)
    }

    pub fn with_policy(
        card_database: Arc<CardDatabase>,
        our_card_numbers: &[String],
        opp_card_numbers: Option<&[String]>,
    ) -> Self {
        let our_counts = resolve_counts(&card_database, count_pool(our_card_numbers));
        let (opp_counts, opp_first) = match opp_card_numbers {
            Some(list) => (
                resolve_counts(&card_database, count_pool(list)),
                list.first().cloned(),
            ),
            None => (resolve_counts(&card_database, fair_counts(&card_database)), None),
        };
        let fallback_id = card_database
            .iter_cards()
            .map(|(_, c)| c)
            .filter(|c| !matches!(c.card_type, crate::card::CardType::Energy))
            .min_by_key(|c| c.card_no.as_ref())
            .and_then(|c| card_database.card_no_to_id.get(c.card_no.as_ref()).copied());
        let resolve_first = |first: &Option<String>| -> Option<i16> {
            first
                .as_ref()
                .and_then(|cn| card_database.card_no_to_id.get(cn.as_str()).copied())
        };
        let our_first = our_card_numbers.first().cloned();
        let our_first_id = resolve_first(&our_first);
        let opp_first_id = resolve_first(&opp_first);

        let mut energy_ids: Vec<i16> = card_database
            .iter_cards()
            .filter(|(_, c)| c.is_energy())
            .map(|(id, _)| id)
            .collect();
        crate::rng::shuffle_slice(&mut energy_ids);

        Self {
            card_database,
            our_counts,
            opp_counts,
            our_first,
            opp_first,
            our_first_id,
            opp_first_id,
            fallback_id,
            energy_ids,
        }
    }

    pub fn sample(&self, obs: &PublicObservation) -> GameState {
        let my_player = self.build_player(
            &obs.me,
            &self.our_counts,
            self.our_first.as_deref(),
            self.our_first_id,
        );
        let opp_player = self.build_player(
            &obs.opp,
            &self.opp_counts,
            self.opp_first.as_deref(),
            self.opp_first_id,
        );

        let mut gs = GameState::new(my_player, opp_player, Arc::clone(&self.card_database));
        gs.current_phase = obs.current_phase;
        gs.current_turn_phase = obs.current_turn_phase;
        gs.turn_number = obs.turn_number;
        gs.game_result = obs.game_result.clone();
        for (i, &cid) in obs.resolution_zone.iter().enumerate() {
            // C8: tag the real owner from the observation's parallel
            // owners vec. A missing tag (desynced zone / legacy obs)
            // falls back to seat 0 — the old hard default, now the
            // explicit last resort instead of the only path.
            let owner = obs.resolution_zone_owners.get(i).copied().unwrap_or(0);
            gs.resolution_zone.add_card_for_owner(cid, owner);
        }
        gs
    }

    fn build_player(
        &self,
        view: &PlayerView,
        base_counts: &[(String, i16, usize)],
        first_card_no: Option<&str>,
        first_id: Option<i16>,
    ) -> Player {
        let mut player = Player::new(String::new(), String::new(), view.is_first_attacker);

        for &cid in &view.hand {
            player.hand.add_card(cid);
        }

        player.stage.stage = view.stage;
        for i in 0..3 {
            for &cid in &view.under_cards[i] {
                player.stage.push_under(i, cid);
            }
        }

        for &cid in &view.energy_zone {
            player.energy_zone.add_card_wait(cid);
        }
        player
            .energy_zone
            .set_active_count(view.active_energy_count.u8_count());

        for &cid in &view.waitroom {
            player.waitroom.add_card(cid);
        }
        for &cid in &view.success_zone {
            player.success_live_card_zone.add_card(cid);
        }
        for &cid in &view.live_zone {
            player.live_card_zone.add_card(cid);
        }

        // Track HOW MANY of each card_no we've seen (not just whether seen).
        // The base pool may have multiple copies of the same card_no.
        let mut seen_counts: HashMap<String, usize> = HashMap::default();
        let mut count_seen = |cid: i16| {
            if let Some(card) = self.card_database.get_card(cid) {
                // Borrowed-key probe first: only the first sighting of a
                // card_no allocates its String key (S5).
                let key: &str = card.card_no.as_ref();
                match seen_counts.get_mut(key) {
                    Some(v) => *v += 1,
                    None => {
                        seen_counts.insert(key.to_string(), 1);
                    }
                }
            }
        };
        for &cid in &view.hand {
            count_seen(cid);
        }
        for &cid in &view.stage {
            if cid >= 0 {
                count_seen(cid);
            }
        }
        for uc in &view.under_cards {
            for &cid in uc {
                count_seen(cid);
            }
        }
        for &cid in &view.energy_zone {
            count_seen(cid);
        }
        for &cid in &view.waitroom {
            count_seen(cid);
        }
        for &cid in &view.success_zone {
            count_seen(cid);
        }
        for &cid in &view.live_zone {
            count_seen(cid);
        }

        // Remaining pool: precomputed base counts (sorted by card_no —
        // the sort is what makes the pre-shuffle order a function of
        // the counts rather than of HashMap iteration order, S5) minus
        // everything publicly seen.
        // i16 remaining pool (S5 step 2): same positions/order as the
        // former Vec<String> (ids pre-resolved; -1 = unresolvable
        // card_no, skipped by the fills below exactly as the
        // per-card lookup failures were).
        let mut remaining: Vec<i16> = Vec::new();
        for (_cn, id, total) in base_counts {
            let seen = seen_counts.get(_cn.as_str()).copied().unwrap_or(0);
            let avail = total.saturating_sub(seen);
            for _ in 0..avail {
                remaining.push(*id);
            }
        }
        crate::rng::shuffle_slice(&mut remaining);

        // Unresolvable card numbers carry -1 and can never be placed. They
        // must be removed BEFORE sampling: a skipped -1 still consumed a
        // position, so `drain(0..sampled)` below removed the wrong prefix and
        // one card instance could end up in both the hand and the deck.
        remaining.retain(|&id| id >= 0);

        // Sample opponent's hand from remaining pool
        let hand_known = view.hand.len();
        let hand_to_sample = view.hand_size.saturating_sub(hand_known);
        let mut sampled = 0usize;
        for i in 0..hand_to_sample {
            if i < remaining.len() {
                player.hand.add_card(remaining[i]);
                sampled += 1;
            }
        }
        remaining.drain(0..sampled);

        // Fill main deck with remaining cards. This repeats an id once per
        // available copy (a world represents N copies by N entries of the same
        // id), so it must NOT go through the conservation diagnostic - the
        // same reason the padding loop below uses the simulated form. Routing
        // it through `add_to_bottom` made [DECK_DUP] fire on correct
        // simulations (measured: 31 errors in one 500-game smoke). Whether a
        // duplicate is real or simulated cannot be told from the id alone -
        // inside a simulated world the ability code also moves padded ids.
        for &cid in &remaining {
            player.main_deck.add_to_bottom_simulated(cid);
        }
        // Pad if deck is still too small (extra copies of available cards).
        // This repeats an id on purpose, so it must not go through the
        // conservation diagnostic: the world is a throwaway simulation.
        while player.main_deck.cards.len() < view.main_deck_size {
            let pad_id = match first_card_no {
                Some(_) => first_id,
                None => self.fallback_id,
            };
            match pad_id {
                Some(cid) => {
                    player.main_deck.add_to_bottom_simulated(cid);
                }
                None => break,
            }
        }

        // Energy deck — fill with any energy card ID
        for _ in 0..view.energy_deck_size {
            let eid = if !self.energy_ids.is_empty() {
                self.energy_ids[0]
            } else {
                0i16
            };
            player.energy_deck.add_card(eid);
        }

        player
    }

    // (fallback_card_no precomputed in `with_policy` — `min_by_key`
    // over the id-ordered table, the deterministically smallest
    // non-energy card_no, unchanged value.)
}
