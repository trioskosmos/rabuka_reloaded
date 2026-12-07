//! Card conservation invariant.
//!
//! Every card in a game is in exactly one physical zone at all times. A batch
//! move that forgets to remove a card from its source (or a drain that pushes
//! the same card twice) duplicates it; a move that removes without placing it
//! loses it. Both are invisible to ordinary tests when the duplicated or lost
//! card is not the one being asserted on.
//!
//! The arena runs this after every action. The check is deliberately a
//! multiset, not a set: a deck legitimately holds several copies of the same
//! print, so `[A, A, B]` must stay `[A, A, B]`.

#[cfg(feature = "no_std")]
use alloc::collections::BTreeMap;
#[cfg(feature = "no_std")]
use alloc::format;
#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
#[cfg(not(feature = "no_std"))]
use std::collections::BTreeMap;

use super::GameState;

fn bump(map: &mut BTreeMap<i16, usize>, card_id: i16) {
    if card_id >= 0 {
        *map.entry(card_id).or_insert(0) += 1;
    }
}

impl GameState {
    /// Every card id in a physical zone, as a multiset.
    ///
    /// This is the zone-only view. `check_card_conservation` adds the
    /// transient buffers (`looked_at_cards`, `revealed_cards`, …) on top,
    /// capped by the expected count, because those buffers sometimes OWN a
    /// card that has been drained from its zone and sometimes merely VIEW a
    /// card that is still in one.
    pub fn physical_card_multiset(&self) -> BTreeMap<i16, usize> {
        let mut out = BTreeMap::new();
        for player in [&self.player1, &self.player2] {
            for &card_id in &player.main_deck.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.energy_deck.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.energy_zone.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.hand.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.waitroom.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.live_card_zone.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.success_live_card_zone.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.exclusion_zone.cards {
                bump(&mut out, card_id);
            }
            for &card_id in &player.stage.stage {
                bump(&mut out, card_id);
            }
            for under in &player.stage.under_cards {
                for &card_id in under {
                    bump(&mut out, card_id);
                }
            }
            // Duplicate members wait here between the placement decision and
            // the actual stage write. They are still physical cards.
            for pending in &player.stage.pending_duplicate_members {
                for (card_id, under) in pending {
                    bump(&mut out, *card_id);
                    for &under_id in under {
                        bump(&mut out, under_id);
                    }
                }
            }
        }
        for &card_id in &self.resolution_zone.cards {
            bump(&mut out, card_id);
        }
        out
    }

    /// Physical zones plus transient buffers that currently own a card.
    ///
    /// A buffer entry is counted only while the physical count is below the
    /// expected count. That handles both real shapes without guessing:
    /// - a `look_at` drains the deck into `looked_at_cards` (buffer owns it),
    /// - a primary yell keeps its cards in `resolution_zone` and mirrors them
    ///   in `revealed_cards` (buffer only views them, so it must not double
    ///   count).
    fn accounted_card_multiset(
        &self,
        expected: &BTreeMap<i16, usize>,
    ) -> BTreeMap<i16, usize> {
        let mut out = self.physical_card_multiset();
        let mut account = |card_id: i16| {
            if card_id < 0 {
                return;
            }
            let want = expected.get(&card_id).copied().unwrap_or(0);
            let got = out.get(&card_id).copied().unwrap_or(0);
            if got < want {
                *out.entry(card_id).or_insert(0) += 1;
            }
        };
        for &card_id in &self.looked_at_cards {
            account(card_id);
        }
        for &card_id in &self.revealed_cards {
            account(card_id);
        }
        for &card_id in &self.revealed_cost_cards {
            account(card_id);
        }
        for &card_id in &self.initial_yell_revealed_cards {
            account(card_id);
        }
        for &card_id in &self.re_yell_revealed_cards {
            account(card_id);
        }
        for &card_id in &self.player1_cheer_revealed_cards {
            account(card_id);
        }
        for &card_id in &self.player2_cheer_revealed_cards {
            account(card_id);
        }
        out
    }

    /// Where a card currently sits, for a conservation failure diagnostic.
    fn card_location_labels(&self, card_id: i16) -> Vec<&'static str> {
        let mut labels = Vec::new();
        for (player, prefix) in [(&self.player1, "p1"), (&self.player2, "p2")] {
            if player.main_deck.cards.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.main_deck" } else { "p2.main_deck" });
            }
            if player.energy_deck.cards.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.energy_deck" } else { "p2.energy_deck" });
            }
            if player.energy_zone.cards.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.energy_zone" } else { "p2.energy_zone" });
            }
            if player.hand.cards.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.hand" } else { "p2.hand" });
            }
            if player.waitroom.cards.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.waitroom" } else { "p2.waitroom" });
            }
            if player.live_card_zone.cards.contains(&card_id) {
                labels.push(if prefix == "p1" {
                    "p1.live_card_zone"
                } else {
                    "p2.live_card_zone"
                });
            }
            if player.success_live_card_zone.cards.contains(&card_id) {
                labels.push(if prefix == "p1" {
                    "p1.success_live_card_zone"
                } else {
                    "p2.success_live_card_zone"
                });
            }
            if player.exclusion_zone.cards.contains(&card_id) {
                labels.push(if prefix == "p1" {
                    "p1.exclusion_zone"
                } else {
                    "p2.exclusion_zone"
                });
            }
            if player.stage.stage.contains(&card_id) {
                labels.push(if prefix == "p1" { "p1.stage" } else { "p2.stage" });
            }
            if player.stage.under_cards.iter().any(|u| u.contains(&card_id)) {
                labels.push(if prefix == "p1" {
                    "p1.under_cards"
                } else {
                    "p2.under_cards"
                });
            }
            if player
                .stage
                .pending_duplicate_members
                .iter()
                .any(|p| p.iter().any(|(id, _)| *id == card_id))
            {
                labels.push(if prefix == "p1" {
                    "p1.pending_duplicate_members"
                } else {
                    "p2.pending_duplicate_members"
                });
            }
        }
        if self.resolution_zone.cards.contains(&card_id) {
            labels.push("resolution_zone");
        }
        labels
    }

    /// Compare the current physical multiset against `expected`.
    ///
    /// The error names both sides of every difference so a failed arena game
    /// says which card was duplicated or lost, not merely that the totals
    /// disagree.
    pub fn check_card_conservation(
        &self,
        expected: &BTreeMap<i16, usize>,
    ) -> Result<(), String> {
        let actual = self.accounted_card_multiset(expected);
        if &actual == expected {
            return Ok(());
        }
        let mut lines = Vec::new();
        for (&card_id, &want) in expected {
            let got = actual.get(&card_id).copied().unwrap_or(0);
            if got != want {
                let where_it_is = self.card_location_labels(card_id);
                lines.push(format!(
                    "card {card_id}: expected {want}, found {got} at {:?}",
                    where_it_is
                ));
            }
        }
        for (&card_id, &got) in &actual {
            if !expected.contains_key(&card_id) {
                lines.push(format!("card {card_id}: expected 0, found {got}"));
            }
        }
        let tail = if self.debug_trace.is_empty() {
            String::new()
        } else {
            let start = self.debug_trace.len().saturating_sub(8);
            format!(
                " | recent trace: {}",
                self.debug_trace[start..].join(" | ")
            )
        };
        Err(format!(
            "card conservation violated: {}{}",
            lines.join("; "),
            tail
        ))
    }
}
