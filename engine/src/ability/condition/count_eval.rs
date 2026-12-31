//! Count-route evaluators (`get_count_for_condition` and its helpers), split
//! out of `card_count.rs` so zone/stage counting and count-route resolution
//! live in separate modules. All methods are on `ConditionContext`.

use super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util;
use crate::card::{ComparisonTarget, Condition};
use crate::core::constants::CountCast;
use crate::HashMap;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    pub(crate) fn count_for_player_target(
        &self,
        player: &crate::player::Player,
        location: &str,
        comparison_type: Option<&str>,
    ) -> u8 {
        let zone = ZoneId::from_str(location);
        match comparison_type {
            Some("score") => {
                let is_live_zone = zone.is_none_or(|z| {
                    matches!(z, ZoneId::LiveCardZone | ZoneId::SuccessLiveZone)
                });

                if is_live_zone {
                    let cheer_blade = self.game_state.cheer_count_by_id(&player.id);
                    let constant_bonus = self.game_state.score_bonus_by_id(&player.id);

                    let score_flat: HashMap<i16, i16> = self
                        .game_state
                        .mods
                        .score_modifiers
                        .iter()
                        .map(|(&k, e)| (k, e.total()))
                        .collect();

                    let live_score = player.live_card_zone.calculate_live_score(
                        &self.game_state.card_database,
                        0,
                        player.stage_hearts.as_ref(),
                        Some(&self.game_state.mods.need_heart_modifiers),
                        Some(&score_flat),
                        0,
                    );

                    let success_score = {
                        let mut total = 0u8;
                        for &card_id in player.success_live_card_zone.cards.iter() {
                            if let Some(card) = self.game_state.card_database.get_card(card_id) {
                                let modifier = score_flat.get(&card_id).copied().unwrap_or(0);
                                total = total.saturating_add(crate::constants::effective_stat(
                                    card.get_score(),
                                    modifier,
                                ));
                            }
                        }
                        total
                    };

                    return match zone {
                        Some(ZoneId::LiveCardZone) => player.live_card_zone.calculate_live_score(
                            &self.game_state.card_database,
                            cheer_blade,
                            player.stage_hearts.as_ref(),
                            Some(&self.game_state.mods.need_heart_modifiers),
                            Some(&score_flat),
                            constant_bonus,
                        ),
                        Some(ZoneId::SuccessLiveZone) => {
                            // ver.1.09 / PL!-bp8-013-N: while the owner's 常時
                            // reference bonus is active AND their success zone
                            // holds at least one card, the referenced total is
                            // +2 (「自分の成功ライブカード置き場にカードがある
                            // かぎり、その合計の値を＋２する」).
                            let ref_bonus = if player.success_live_card_zone.cards.is_empty() {
                                0u8
                            } else {
                                crate::constants::saturate_u8(if player.id
                                    == self.game_state.player1.id
                                {
                                    self.game_state.mods.p1_success_zone_score_ref_bonus
                                } else {
                                    self.game_state.mods.p2_success_zone_score_ref_bonus
                                } as i32)
                            };
                            success_score.saturating_add(ref_bonus)
                        }
                        None => {
                            live_score
                                + success_score
                                + cheer_blade
                                + crate::constants::saturate_u8(constant_bonus as i32)
                        }
                        _ => 0,
                    };
                }

                let mut total_score = 0;
                let cards: Vec<i16> = match ZoneId::from_str(location) {
                    Some(ZoneId::SuccessLiveZone) => player.success_live_card_zone.cards.to_vec(),
                    Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
                    None => player
                        .success_live_card_zone
                        .cards
                        .iter()
                        .chain(player.live_card_zone.cards.iter())
                        .copied()
                        .collect::<Vec<i16>>(),
                    _ => Vec::new(),
                };
                for card_id in &cards {
                    if let Some(card) = self.game_state.card_database.get_card(*card_id) {
                        total_score += card.score.unwrap_or(0);
                    }
                }
                total_score
            }
            Some("cost") => {
                // `effective_stat` already saturates per card, so the running
                // total only has to guard its own accumulation — three stage
                // members can each sit at u8::MAX.
                let mut total_cost: u8 = 0;
                for card_id in &player.stage.stage {
                    if *card_id != -1 && self.game_state.card_database.get_card(*card_id).is_some()
                    {
                        total_cost =
                            total_cost.saturating_add(self.effective_condition_cost(*card_id));
                    }
                }
                total_cost
            }
            Some("energy") => player.energy_zone.cards.len().u8_count(),
            _ => self.zone_len(player, location),
        }
    }

    /// The count for 「それがスコアN以上の『X』のライブカードの場合」 where 「それ」 is
    /// what the preceding step moved or selected, not a zone.
    ///
    /// EVERY matching card must clear the threshold, so the count is the minimum
    /// over the matches. No match at all yields 0, which fails the comparison —
    /// "no card qualified" is not the same as "the threshold was met".
    fn count_for_preceding_moved_score(&self, condition: &Condition) -> u8 {
        let card_db = &self.game_state.card_database;
        let pool = self.moved_card_pool();
        let mut matched_min: Option<u8> = None;
        for &id in &pool {
            if id == -1 {
                continue;
            }
            if let Some(groups) = self.group_names(condition) {
                if !groups.is_empty()
                    && !groups
                        .iter()
                        .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                {
                    continue;
                }
            }
            if let Some(ref ct) = condition.get_card_type() {
                if !util::card_matches_type(card_db, id, Some(ct)) {
                    continue;
                }
            }
            let s = card_db.get_card(id).and_then(|c| c.score).unwrap_or(0);
            matched_min = Some(matched_min.map_or(s, |m: u8| m.min(s)));
        }
        log::debug!(
            "[SCORE_PRECEDING_MOVED] pool={:?} min={:?}",
            pool,
            matched_min
        );
        matched_min.unwrap_or(0)
    }

    /// Cost of the moved card that best matches `condition` — the `cost`
    /// analogue of [`Self::count_for_preceding_moved_score`].
    ///
    /// Used by 「これにより控え室に置いたカードがコスト13以下の…の場合」, whose
    /// subject is the single card the ability's cost moved. Matching is the
    /// same (groups, card type); the value returned is the MINIMUM cost among
    /// matches, so a condition that names one card cannot be satisfied by an
    /// unrelated expensive card that happened to move in the same batch.
    /// Returns 0 when nothing matches, which fails every `<=` clause — the
    /// right answer for "the card you moved is not the one described".
    fn count_for_preceding_moved_cost(&self, condition: &Condition) -> u8 {
        let card_db = &self.game_state.card_database;
        let pool = self.moved_card_pool();
        let mut matched_min: Option<u8> = None;
        for &id in &pool {
            if id == -1 {
                continue;
            }
            if let Some(groups) = self.group_names(condition) {
                if !groups.is_empty()
                    && !groups
                        .iter()
                        .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                {
                    continue;
                }
            }
            if let Some(ref ct) = condition.get_card_type() {
                if !util::card_matches_type(card_db, id, Some(ct)) {
                    continue;
                }
            }
            let cost = self.effective_condition_cost(id);
            matched_min = Some(matched_min.map_or(cost, |m: u8| m.min(cost)));
        }
        log::debug!(
            "[COST_PRECEDING_MOVED] pool={:?} op={:?} limit={:?} min={:?}",
            pool,
            condition.get_operator(),
            condition.get_cost_limit(),
            matched_min
        );
        matched_min.unwrap_or(0)
    }

    pub(crate) fn get_count_for_condition(&self, condition: &Condition) -> u8 {
        let location = condition.get_location().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let comparison_type = condition.get_comparison_type();
        let resource_type = condition.get_resource_type();
        if comparison_type == Some("score") {
            if condition.get_location().is_none()
                && condition
                    .get_source()
                    .is_some_and(super::is_moved_source)
            {
                return self.count_for_preceding_moved_score(condition);
            }
            // 「自分と相手の成功ライブカード置き場にあるすべてのライブカードのスコアの
            // 合計が10以上であるかぎり」 (PL!-PR-024-PR / PL!N-PR-034-PR) aggregates
            // BOTH seats. `resolve_condition_player("both")` deliberately collapses to
            // self — it exists for the self-vs-opponent comparison shape, where
            // `comparison_target` supplies the other side — so a plain
            // `get_count_for_target(condition, target)` reads only my zone and the
            // opponent's lives are silently dropped from the sum. Add the opponent's
            // half here, where the score total is actually assembled.
            // The sum is only half of the comparison. When `comparison_target` is set
            // (PL!S-pb1-022-L 「スコアが相手と等しい場合」), `comparison_target_count`
            // already supplies the opponent's total as the RIGHT side, and the LEFT
            // side must stay mine alone — folding theirs in here would compare
            // (mine+theirs) against theirs and flip every tied-score clause in the
            // corpus. Only the literal-threshold shape (「…合計が10以上」) needs the
            // other seat folded in, and that one has no `comparison_target`.
            let mut total = self.get_count_for_target(condition, target);
            if self.resolve_target_for_scope(condition) == "both"
                && condition.get_comparison_target().is_none()
            {
                let opp = self.get_count_for_target(condition, "opponent");
                log::debug!(
                    target: "rabuka_engine::ability::condition::card",
                    "[SCORE_BOTH] self={} opponent={} combined={}",
                    total,
                    opp,
                    total.saturating_add(opp)
                );
                total = total.saturating_add(opp);
            }
            return total;
        }
        if let Some(n) = self.count_for_cost_condition(condition, target) {
            return n;
        }
        if resource_type == Some("hand_count") {
            // 「自分と相手の手札の枚数の合計」 (PL!S-pb2-040-L): both
            // players' hands summed. resolve_condition_player("both")
            // collapses to self, so the total needs the explicit sum.
            if target == "both" || condition.get_scope() == Some("both") {
                let total =
                    self.game_state.player1.hand.len() + self.game_state.player2.hand.len();
                log::debug!("[GET_COUNT] hand_count both total={}", total);
                return total.u8_count();
            }
            return self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.hand.len().u8_count());
        }
        if let Some(rt) = resource_type {
            if rt.starts_with("heart") {
                let clean: String = rt.chars().filter(|&c| c != '_').collect();
                let color = crate::card::parse_heart_color(&clean);
                let card_db = &self.game_state.card_database;
                let position = self.position(condition).and_then(|p| p.get_position());
                return self.try_resolve_condition_player(target).map_or(0, |p| {
                    Self::heart_count_at_or_all(
                        p,
                        card_db,
                        color,
                        position,
                        self.group_names(condition),
                    )
                });
            }
        }
        if resource_type == Some("surplus_heart") {
            return self.count_surplus_heart(condition, target);
        }
        // NOTE: 「自分のステージにエネルギーカードが下にあるメンバーがいる場合」
        // (PL!N-bp5-013-N) also carries `resource_type: energy`, and the branch below
        // short-circuits to the energy-zone length without reading `location` — which is
        // exactly the misreading that made the clause ask 「do I have energy?」 instead of
        // 「does anyone on my stage have energy beneath them?」. It is handled in
        // `resolve_zone_card_count`, which is where a `card_count_condition` is actually
        // counted; this function is not on that path.
        if resource_type == Some("energy") {
            // 「自分と相手のエネルギーの合計」 (PL!S-pb2-040-L): summed.
            if target == "both" || condition.get_scope() == Some("both") {
                let total = self.game_state.player1.energy_zone.cards.len()
                    + self.game_state.player2.energy_zone.cards.len();
                log::debug!("[GET_COUNT] resource_type=energy both total={}", total);
                return total.u8_count();
            }
            let count = self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.energy_zone.cards.len().u8_count());
            log::debug!(
                "[GET_COUNT] resource_type=energy target={} → {}",
                target,
                count
            );
            return count;
        }
        // 「すべて同じユニット名を持つカードの場合」 (PL!S-pb2-020-N):
        // the compared quantity is the number of DISTINCT unit names
        // among the preceding step's moved cards (unitless cards each
        // count as their own name, so any unitless card breaks the
        // all-same-unit verdict). Compared against count=1 with "=".
        if condition.get_same_unit_name().unwrap_or(false)
            && condition
                .get_source()
                .is_some_and(super::is_moved_source)
        {
            let card_db = &self.game_state.card_database;
            let mut units: Vec<String> = Vec::new();
            let mut unitless = 0u8;
            for &cid in self.moved_cards.iter() {
                if cid == -1 {
                    continue;
                }
                let unit = card_db
                    .get_card(cid)
                    .and_then(|c| c.unit.as_deref())
                    .unwrap_or("");
                if unit.is_empty() {
                    unitless += 1;
                } else if !units.iter().any(|u| u == unit) {
                    units.push(unit.to_string());
                }
            }
            let distinct = (units.len() + unitless as usize).u8_count();
            log::debug!(
                "[GET_COUNT] same_unit_name distinct_units={} unitless={} moved={}",
                units.len(),
                unitless,
                self.moved_cards.len()
            );
            return distinct;
        }
        // For preceding_moved conditions, count matching cards in moved_cards
        // rather than summing costs (fixes wrong log display for card_count_condition).
        if location.is_empty()
            && condition
                .get_source()
                .is_some_and(super::is_moved_source)
            && !self.moved_cards.is_empty()
        {
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            let hc: &[String] = condition.get_heart_colors().unwrap_or(&[]);
            let card_db = &self.game_state.card_database;
            let count: u8 = self
                .moved_cards
                .iter()
                .filter(|&&cid| {
                    if cid == -1 {
                        return false;
                    }
                    if let Some(card_type) = ct {
                        if !util::card_matches_type(card_db, cid, Some(card_type)) {
                            return false;
                        }
                    }
                    if !hc.is_empty() && !util::card_matches_heart_colors(card_db, cid, hc) {
                        return false;
                    }
                    if !util::card_matches_characters(card_db, cid, condition.get_characters()) {
                        return false;
                    }
                    true
                })
                .count()
                .u8_count();
            return count;
        }

        // Fallback: when revealed_cards was consumed by a preceding move_cards
        // (Kosuzu pattern: step 2 moves the card from revealed_cards to hand,
        // then step 3 needs to check the SAME card's cost against the chosen
        // number). Try moved_cards as a fallback source.
        if location.is_empty()
            && self.game_state.revealed_cards.is_empty()
            && !self.moved_cards.is_empty()
        {
            let total = self.total_effective_cost(self.moved_cards);
            if total > 0 {
                return total;
            }
        }
        // Q291 — SELF CONTROL!!'s live-count comparison. `get_count_for_target`
        // handles the opponent side; the LEFT side comes through here, so it
        // needs the same owner-scoped yell-reveal count. The shape is unique in
        // the corpus (card_type live_card + no location + comparison_target).
        if location.is_empty()
            && condition
                .get_card_type()
                .is_some_and(|ct| ct.as_str() == "live_card")
            && condition.get_comparison_target().is_some()
            && !self.game_state.revealed_cards.is_empty()
        {
            let n = self.yell_revealed_live_count(target);
            log::debug!("[YELL_LIVE_COUNT] condition target={} count={}", target, n);
            return n;
        }
        // Fallback for conditions referencing revealed cards without
        // explicit comparison_type (e.g. "選んだ数以下の場合" in Kosuzu).
        // Use the cost of revealed cards when available — scoped to the
        // condition's seat (E9), never the raw pooled vector.
        let scoped_revealed = self.revealed_cards_scoped_to(Some(target));
        if location.is_empty() && !scoped_revealed.is_empty() {
            log::debug!("[REVEALED_COST_FALLBACK] target={} scoped_revealed={:?}", target, scoped_revealed);
            return self.total_effective_cost(&scoped_revealed);
        }
        let player = self.try_resolve_condition_player(target);
        // Character-name zone count: when a comparison condition specifies
        // `characters` (e.g. "これにより「桜内梨子」か「渡辺曜」を手札に加えた場合")
        // against a location, count the matching cards rather than returning the
        // raw zone length. Otherwise a hand with any cards would satisfy count>=1
        // regardless of which character was actually moved.
        if let Some(chars) = condition.get_characters() {
            if !chars.is_empty() && !location.is_empty() {
                let card_db = &self.game_state.card_database;
                // Prefer cards moved by the preceding effect (this is a
                // "これにより…を手札に加えた場合" result check). This avoids a
                // false positive when a matching character was ALREADY in the
                // zone before the effect ran. Fall back to the whole zone.
                let source_cards: SmallVec<[i16; 8]> = if !self.moved_cards.is_empty() {
                    self.moved_cards.iter().copied().collect()
                } else {
                    player.map_or_else(SmallVec::new, |p| {
                        util::zone_cards(p, location).iter().copied().collect()
                    })
                };
                let matching: u8 = source_cards
                    .iter()
                    .filter(|&&cid| util::card_matches_characters(card_db, cid, Some(chars)))
                    .count()
                    .u8_count();
                return matching;
            }
        }
        player.map_or(0, |p| self.zone_len(p, location))
    }

    /// `comparison_type == "cost"` block of `get_count_for_condition`,
    /// extracted verbatim (A12/D103): `Some(v)` = the dispatcher returns
    /// `v`, `None` = fall through to the resource arms below.
    fn count_for_cost_condition(&self, condition: &Condition, target: &str) -> Option<u8> {
        if condition.get_comparison_type() != Some("cost") {
            return None;
        }
        // 「これにより控え室に置いたカードがコスト13以下の…の場合」 — the
        // clause is about the card THIS ability's cost moved, so the cost
        // read must be that card's, not an aggregate over the zone it now
        // sits in. The zone paths below sum (or maximise) the costs of
        // every matching card, which turns a second 『蓮ノ空』 member in the
        // waitroom into a different verdict on a single-card clause —
        // Q346's own scenario puts one there. `source: preceding_moved` is
        // how the parser marks this reading; the score analogue above
        // (`count_for_preceding_moved_score`) is the same shape.
        if condition
            .get_source()
            .is_some_and(super::is_moved_source)
        {
            return Some(self.count_for_preceding_moved_cost(condition));
        }
        if condition.get_location().is_none()
            || condition.get_location() == Some("revealed_cards")
        {
            let card_db = &self.game_state.card_database;
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            // When a preceding move_cards consumed the reveal (Kosuzu
            // pattern: branch 1 moves the card out of revealed_cards, then
            // branch 4 checks the SAME card's cost), fall back to the moved
            // cards so the cost is still read. Only relevant for
            // `location: revealed_cards`; the location-empty path keeps its
            // own fallback below.
            let revealed = self.revealed_cards_scoped(condition);
            let source = if revealed.is_empty()
                && condition.get_location() == Some("revealed_cards")
            {
                log::debug!(
                    "cond cost+revealed_cards: revealed empty, falling back to moved_cards ({})",
                    self.moved_cards.len()
                );
                self.moved_cards.to_vec()
            } else {
                revealed
            };
            return Some(
                source
                    .iter()
                    .filter(|&&id| ct.is_none() || util::card_matches_type(card_db, id, ct))
                    .map(|&id| self.effective_condition_cost(id))
                    .sum(),
            );
        }
        // comparison_type=cost + comparison_target=self means individual
        // cost comparison ("このメンバーよりコストの大きいメンバー").
        // Return the MAXIMUM cost among matching cards so the caller
        // can compare it against the self card's cost via compare_counts.
        // When comparison_target != "self", the condition uses total sum
        // (handled by count_for_player_target instead).
        if condition.get_comparison_target() == Some(ComparisonTarget::Self_) {
            let Some(player) = self.try_resolve_condition_player(target) else {
                return Some(0);
            };
            let card_db = &self.game_state.card_database;
            let location = condition.get_location().unwrap_or("stage");
            let exclude_id = if condition.get_exclude_self().unwrap_or(false) {
                self.activating_card_id
            } else {
                None
            };
            let mut filter = condition.filter_subset();
            filter.exclude_self = exclude_id;
            let groups_vec = self.group_names(condition).map(|v| v.to_vec());
            filter.groups = groups_vec.as_deref();
            let mut max_cost: u8 = 0;
            for id in util::zone_cards_occupied(player, location) {
                if !filter.matches_with_mods(card_db, id, false, Some(&self.game_state.mods)) {
                    continue;
                }
                if let Some(base) = card_db.get_card(id).and_then(|c| c.cost) {
                    let v = self.game_state.mods.effective_cost(id, base);
                    if v > max_cost {
                        max_cost = v;
                    }
                }
            }
            return Some(max_cost);
        }
        // Fallback for cost comparison with specific location and non-self
        // target (e.g. "自分のステージにいる『蓮ノ空』のメンバーのコストの
        // 合計が、相手のステージにいるメンバーのコストの合計より高い").
        // Sum modified costs with group/type filtering.
        if let Some(loc) = condition.get_location() {
            if !loc.is_empty() {
                let Some(player) = self.try_resolve_condition_player(target) else {
                    return Some(0);
                };
                let card_db = &self.game_state.card_database;
                let total: u8 = util::zone_cards_occupied(player, loc)
                    .filter(|&id| {
                        if let Some(groups) = self.group_names(condition) {
                            if !groups.is_empty()
                                && !groups
                                    .iter()
                                    .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                            {
                                return false;
                            }
                        }
                        if let Some(ref ct) = condition.get_card_type() {
                            if !util::card_matches_type(card_db, id, Some(ct)) {
                                return false;
                            }
                        }
                        true
                    })
                    .map(|id| self.effective_condition_cost(id))
                    .sum();
                return Some(total);
            }
        }
        None
    }

    fn count_surplus_heart(&self, condition: &Condition, target: &str) -> u8 {
        // delta=true means the condition should check the count that was LOST
        // by the preceding action, not the current absolute surplus.
        if condition.get_delta() == Some(true) {
            return self.game_state.mods.last_surplus_loss_count;
        }
        // After live clearance the computed surplus count is stored on GameState.
        // Prefer the stored snapshot value over a runtime recalculation
        // (includes yell ALL hearts that can fill any color gap).
        if self.game_state.live_surplus_ready_this_turn {
            // Q174: When a heart_colors filter is present (e.g. heart04 for La Bella
            // Patria), read the per-color surplus from the performance snapshot rather
            // than returning the total surplus. ALL hearts (icon_all) are consumed
            // during Phase 4 of allocation to fill color deficits and do NOT contribute
            // to colored surplus; see rules 8.3.15.1.1-8.3.15.1.2. The "treated as any
            // color" in 8.3.15.1.1 is a check-time fiction — surplus is computed from
            // the actual pool indices (colored = 1..6, ALL = 7), not from the
            // functional assignment used during the check.
            // snap.surplus_hearts is populated at live.rs:~148 before LiveSuccess
            // abilities fire, so it is safe to read here.
            if let Some(colors) = condition.get_heart_colors() {
                if let Some(pid) =
                    self.try_resolve_condition_player(target).map(|p| p.id.clone())
                {
                let player_id = &pid;
                for snap in self.game_state.performance_snapshots.iter().rev() {
                    if &snap.player_id == player_id
                        && snap.turn == self.game_state.turn_number
                    {
                        let mut total = 0u8;
                        for hc_str in colors {
                            let color = crate::card::parse_heart_color(hc_str);
                            total += snap.surplus_hearts[color.index()];
                        }
                        return total;
                    }
                }
                }
            }
            return match target {
                "opponent" => self.game_state.opponent_live_surplus_count,
                _ => match self.try_resolve_condition_player(target) {
                    Some(p) if p.id == self.game_state.player1.id => {
                        self.game_state.self_live_surplus_count
                    }
                    Some(_) => self.game_state.opponent_live_surplus_count,
                    None => 0,
                },
            };
        }
        // Fallback: compute from current state (before live clearance or if snapshot
        // unavailable). Supports color-specific surplus via condition.get_heart_colors().
        let Some(player) = self.try_resolve_condition_player(target) else {
            return 0;
        };
        let card_db = &self.game_state.card_database;

        if let Some(colors) = condition.get_heart_colors() {
            let mut total = 0u8;
            for hc_str in colors {
                let color = crate::card::parse_heart_color(hc_str);
                let member_of_color: u8 = player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&id| id != -1)
                    .map(|&id| {
                        card_db
                            .get_card(id)
                            .and_then(|c| c.base_heart.as_ref())
                            .and_then(|bh| bh.hearts.get(&color))
                            .copied()
                            .unwrap_or(0)
                    })
                    .sum();
                let needed_of_color: u8 = player
                    .live_card_zone
                    .cards
                    .iter()
                    .chain(player.success_live_card_zone.cards.iter())
                    .map(|&id| {
                        card_db
                            .get_card(id)
                            .and_then(|c| c.need_heart.as_ref())
                            .and_then(|nh| nh.hearts.get(&color))
                            .copied()
                            .unwrap_or(0)
                    })
                    .sum();
                total += member_of_color.saturating_sub(needed_of_color);
            }
            return total;
        }

        let member_hearts: u8 = player
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
            .sum();
        let needed: u8 = player
            .live_card_zone
            .cards
            .iter()
            .chain(player.success_live_card_zone.cards.iter())
            .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
            .sum();
        member_hearts.saturating_sub(needed)
    }

    /// 「エールにより公開されている自分のライブカードの枚数」 — an owner-scoped
    /// count of LIVES in the yell reveal buffer. Q291: the printed comparison
    /// has `card_type: live_card` and NO location, so the generic fallbacks
    /// below read the total COST of the revealed cards (0 for lives) instead of
    /// their number, making 「自分の枚数が相手より多い場合」 permanently false.
    fn yell_revealed_live_count(&self, target: &str) -> u8 {
        let db = &self.game_state.card_database;
        util::revealed_cards_of(self.game_state, target)
            .into_iter()
            .filter(|&id| util::card_matches_type(db, id, Some("live_card")))
            .count()
            .u8_count()
    }

    pub(crate) fn get_count_for_target(&self, condition: &Condition, target: &str) -> u8 {
        let location = condition.get_location().unwrap_or("");
        if location.is_empty()
            && condition
                .get_card_type()
                .is_some_and(|ct| ct.as_str() == "live_card")
            && !self.game_state.revealed_cards.is_empty()
        {
            let n = self.yell_revealed_live_count(target);
            log::debug!("[YELL_LIVE_COUNT] target={} count={}", target, n);
            return n;
        }
        let resource_type = condition.get_resource_type();
        let comparison_type = condition.get_comparison_type();
        if resource_type == Some("energy") {
            if target == "both" || condition.get_scope() == Some("both") {
                let total = self.game_state.player1.energy_zone.cards.len()
                    + self.game_state.player2.energy_zone.cards.len();
                return total.u8_count();
            }
            return self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.energy_zone.cards.len().u8_count());
        }
        let Some(player) = self.try_resolve_condition_player(target) else {
            return 0;
        };
        let mut count = self.count_for_player_target(player, location, comparison_type);
        if count == 0 && location.is_empty() {
            if let Some(locs) = condition.get_locations() {
                let mut combined: Vec<i16> = Vec::new();
                for loc in locs {
                    let cards = crate::ability::util::zone_cards(player, loc.as_str());
                    combined.extend_from_slice(cards);
                }
                let card_db = &self.game_state.card_database;
                let card_type_filter = condition.get_card_type().map(|ct| ct.as_str());
                let mut filter = condition.filter_subset();
                filter.card_type = card_type_filter;
                filter.cost_operator = condition.get_operator();
                count = crate::ability::util::count_matching(&combined, card_db, &filter, false);
            }
        }
        count
    }

    pub(crate) fn get_group_card_count(&self, condition: &Condition) -> u8 {
        let group_filter = self.group_names(condition);
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);
        let group_name = group_filter.and_then(|g| g.first().map(|s| s.as_str()));

        let is_aggregate = condition.get_aggregate() == Some("total");

        if is_aggregate {
            let Some(p) = player else {
                return 0;
            };
            let location = condition.get_location().unwrap_or("");
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            return match ZoneId::from_str(location) {
                Some(ZoneId::Stage) => self.sum_group_hearts_in_stage(p, group_name),
                Some(ZoneId::LiveCardZone) => self.sum_group_filtered_zone(
                    &p.live_card_zone.cards,
                    ct,
                    group_name,
                    |card| {
                        card.need_heart
                            .as_ref()
                            .map(|nh| nh.hearts.values_sum())
                            .unwrap_or(0)
                    },
                ),
                Some(ZoneId::SuccessLiveZone) => self.sum_group_filtered_zone(
                    &p.success_live_card_zone.cards,
                    ct,
                    group_name,
                    |card| card.score.unwrap_or(0),
                ),
                _ => 0,
            };
        }

        let ct = condition.get_card_type().map(|ct| ct.as_str());
        let exc = condition.get_exclude_characters();

        // Preceding-moved path: check recently moved cards instead of a zone.
        if condition
            .get_source()
            .is_some_and(super::is_moved_source)
        {
            // E1: shared resolution — entry snapshot wins over the global
            // batch (this copy used to prefer global; see preceding_moved_pool).
            let moved_source: SmallVec<[i16; 8]> = self.preceding_moved_pool();
            // Full filter, not just group + card_type. `count_group_cards_in_cards`
            // silently ignored `cost_limit` and `card_property`, so
            // 「それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』の
            // メンバーカードがある場合」 (PL!N-bp8-030-L) matched ANY 虹ヶ咲 member
            // among the moved cards — the printed cost and blade-heart bounds
            // never rejected anything.
            let matching = self.matching_card_ids(
                &moved_source,
                ct,
                group_filter,
                condition.get_heart_colors().unwrap_or(&[]),
                condition.get_cost_limit(),
                condition.get_cost_limit_operator().map(|o| o.as_str()),
                None,
                condition.get_original_value().unwrap_or(false),
                condition,
            );
            return matching.len().u8_count();
        }

        // When `locations` has multiple entries, count across all listed zones.
        // This handles zone-transition conditions (e.g. "card in live_card_zone OR discard").
        if let Some(locs) = condition.get_locations() {
            if locs.len() >= 2 {
                let Some(p) = player else {
                    return 0;
                };
                let mut total = 0u8;
                for loc in locs {
                    let cards = crate::ability::util::zone_cards(p, loc.as_str());
                    total += self.count_group_cards_in_cards(cards, group_filter, ct, exc);
                }
                return total;
            }
        }

        let location = condition.get_location().unwrap_or("");
        // Default to stage when location is empty but position is set
        // (e.g. "センターエリアにμ'sのメンバーがいる場合" → position=center, location is inferred as stage).
        let location = if location.is_empty() && self.position(condition).is_some() {
            "stage"
        } else {
            location
        };
        let Some(p) = player else {
            return 0;
        };
        match ZoneId::from_str(location) {
            Some(ZoneId::Stage) => {
                self.count_group_cards_in_cards(&p.stage.stage, group_filter, ct, exc)
            }
            Some(ZoneId::Hand) => {
                self.count_group_cards_in_cards(&p.hand.cards, group_filter, ct, exc)
            }
            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                self.count_group_cards_in_cards(&p.waitroom.cards, group_filter, ct, exc)
            }
            Some(ZoneId::LiveCardZone) => {
                self.count_group_cards_in_cards(&p.live_card_zone.cards, group_filter, ct, exc)
            }
            Some(ZoneId::SuccessLiveZone) => self.count_group_cards_in_cards(
                &p.success_live_card_zone.cards,
                group_filter,
                ct,
                exc,
            ),
            Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => {
                self.count_group_cards_in_cards(&p.energy_zone.cards, group_filter, ct, exc)
            }
            _ => 0,
        }
    }
}
