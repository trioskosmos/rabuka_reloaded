use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_setup::{generate_possible_actions, Action, ActionType};
use rabuka_engine::turn::TurnEngine;

use super::{trace, TestGame};

pub fn answer_choice(game: &mut TestGame, idx: usize) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. }
            if target == "position|destination" || target == "area_select" =>
        {
            game.select_generated(idx);
        }
        Choice::SelectPosition { .. } => game.select_generated(idx),
        // §4.6: mandatory option-prompt variants are answered through the
        // scalar option channel (`select_option`). `select_indices(&[idx])`
        // only worked by accident for `SelectAutoAbility` (it reads card_id,
        // not indices) and always resolved to option 0 regardless of idx.
        Choice::SelectHeartColor { .. }
        | Choice::SelectHeartType { .. }
        | Choice::SelectAutoAbility { .. }
        | Choice::SelectLiveSuccess { .. } => game.select_option(idx as i16),
        _ => game.select_indices(&[idx]),
    }
}

pub(super) fn choice_type(choice: &Choice) -> &'static str {
    match choice {
        Choice::SelectCard { .. } => "SelectCard",
        Choice::SelectTarget { .. } => "SelectTarget",
        Choice::SelectPosition { .. } => "SelectPosition",
        Choice::SelectHeartColor { .. } => "SelectHeartColor",
        Choice::SelectHeartType { .. } => "SelectHeartType",
        Choice::SelectAutoAbility { .. } => "SelectAutoAbility",
        Choice::SelectLiveSuccess { .. } => "SelectLiveSuccess",
    }
}

impl TestGame {
    pub fn has_pending_choice(&self) -> bool {
        super::progress();
        self.state.has_pending_choice()
    }

    pub fn get_pending_choice(&self) -> &Choice {
        super::progress();
        self.state.get_pending_choice().expect("No pending choice")
    }

    /// Drain every pending prompt: decline the skippable ones, answer the rest
    /// with their first option. Returns the prompt kinds, in the order seen.
    ///
    /// This is the general form of the suite's ~140 hand-rolled
    /// `while has_pending_choice() { select_indices(&[]) }` loops, and the
    /// difference is the half those loops got wrong. Declining is only a
    /// legal answer when `Choice::allow_skip` says so: a mandatory `looked_at`
    /// selection has to be picked from, and `SelectHeartColor`,
    /// `SelectAutoAbility` and `SelectLiveSuccess` are never skippable.
    /// Declining one of those leaves the game parked mid-ability, and the
    /// assertion that usually follows a drain is an *absence* — which is
    /// exactly what a wrong answer produces, so nothing fails. That is the
    /// `drain_zero_may_decline` smell in `engine/tests/TEST_QUALITY.md`.
    ///
    /// Answering goes through [`answer_choice`], which dispatches per kind
    /// (`SelectHeartColor` needs `select_option`, `SelectPosition` needs
    /// `select_generated`), so "pick the first option" means the same thing
    /// for every prompt type.
    #[track_caller]
    pub fn drain_choices(&mut self) -> Vec<&'static str> {
        let mut seen = Vec::new();
        while let Some(choice) = self.state.get_pending_choice().cloned() {
            assert!(
                seen.len() <= 1000,
                "drain_choices: exceeded 1000 prompts — non-terminating choice loop.\n{}",
                self.pending_choice_summary()
            );
            let kind = choice_type(&choice);
            seen.push(kind);
            if choice.allow_skip() {
                self.select_indices(&[]);
            } else {
                answer_choice(self, 0);
            }
        }
        seen
    }

    /// As [`Self::drain_choices`], but declines every prompt it can and
    /// *fails* on the ones it cannot.
    ///
    /// Use this where declining a mandatory prompt would mean the test is
    /// reaching a code path it never meant to: a silent wrong answer in a
    /// test that only asserts absence is the failure mode this exists to
    /// prevent, so a test that cannot state which prompts it expects should
    /// fail loudly rather than drain.
    pub fn decline_all_remaining(&mut self) -> Vec<&'static str> {
        let mut seen = Vec::new();
        while let Some(choice) = self.state.get_pending_choice().cloned() {
            assert!(
                seen.len() <= 1000,
                "decline_all_remaining: exceeded 1000 prompts — non-terminating \
                 choice loop.\n{}",
                self.pending_choice_summary()
            );
            let kind = choice_type(&choice);
            assert!(
                choice.allow_skip(),
                "this {kind} prompt is not skippable: the test has to answer it, \
                 not decline it. Declining leaves the game mid-ability and makes \
                 a later absence assertion pass for the wrong reason. Use \
                 Self::drain_choices() to answer mandatory prompts with their \
                 first option, or answer this one explicitly."
            );
            seen.push(kind);
            self.select_indices(&[]);
        }
        assert!(
            !seen.is_empty(),
            "decline_all_remaining called with no pending choice"
        );
        seen
    }

    /// Answer every pending prompt with its **first option**, but only for the
    /// prompt kinds the caller names.
    ///
    /// This is the drop-in replacement for the suite's blind
    /// `while has_pending_choice() { select_indices(&[0]) }` loops: it makes the
    /// same selection those loops made, and adds the two things they could not
    /// do — name the prompts it expects, and fail on any other prompt instead of
    /// answering it with index 0.
    ///
    /// Prefer this over [`Self::drain_choices`] when the test means "take the
    /// first option at every step": `drain_choices` *declines* skippable prompts,
    /// which is a different outcome on an optional cost or a "you may take 1"
    /// look. Prefer [`Self::drain_choices_strict`] when every prompt is a
    /// `SelectCard` / `SelectAutoAbility`, since it needs no allow-list.
    ///
    /// Answering goes through [`answer_choice`], so "first option" means the same
    /// thing for a position prompt (`select_generated`) as for a card selection
    /// (`select_indices`). That is the bug this helper removes: a blind loop that
    /// answered a `SelectTarget { target: "position|destination" }` with
    /// `select_indices(&[0])` selected the wrong thing and, because the test's
    /// only assertion was an absence, still passed.
    pub fn drain_choices_taking(&mut self, allowed: &[&str]) -> Vec<&'static str> {
        let mut seen = Vec::new();
        while let Some(choice) = self.state.get_pending_choice().cloned() {
            assert!(
                seen.len() <= 1000,
                "drain_choices_taking: exceeded 1000 prompts — non-terminating \
                 choice loop.\n{}",
                self.pending_choice_summary()
            );
            let kind = choice_type(&choice);
            assert!(
                allowed.contains(&kind),
                "drain_choices_taking: unexpected prompt {kind} (allowed: {allowed:?}). \
                 Either add the kind — that is a statement that the test expects it — \
                 or answer this prompt explicitly before draining.\n{}",
                self.pending_choice_summary()
            );
            seen.push(kind);
            answer_choice(self, 0);
        }
        seen
    }

    pub fn select_indices(&mut self, indices: &[usize]) {
        self.do_select_indices(indices)
            .expect("select_indices failed");
    }

    pub fn try_select_indices(&mut self, indices: &[usize]) -> Result<(), String> {
        self.do_select_indices(indices)
    }

    /// ONE selection core: trace + resume + dump. `select_indices` expects
    /// success, `try_select_indices` returns the result.
    fn do_select_indices(&mut self, indices: &[usize]) -> Result<(), String> {
        self.trace_selection(indices);
        let r = self.resume_indices(indices);
        trace::dump_state(self, &self.trace);
        if self.trace.live() {
            trace::emit_result(self, r.is_ok());
        }
        r
    }

    fn trace_selection(&self, indices: &[usize]) {
        if self.trace.live() {
            let s = if indices.is_empty() {
                "-".to_string()
            } else {
                indices
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            };
            trace::emit_action(self, format!("A select {}", s));
        }
    }

    fn resume_indices(&mut self, indices: &[usize]) -> Result<(), String> {
        super::progress();
        // Use the generated-action path exactly when it applies: a SelectCard
        // choice answered with 0 or 1 index. That path is the only check that
        // an index was actually OFFERED by the engine, so its error must
        // propagate - the raw resume below does no bounds/membership check
        // (build_choice_result_select_card just wraps the indices), and
        // discarding the error let a test answer with a card the engine never
        // offered while still looking like it passed.
        let is_select_card = self
            .state
            .get_pending_choice()
            .is_some_and(|c| matches!(c, Choice::SelectCard { .. }));
        if is_select_card && indices.len() <= 1 {
            self.select_via_generated(indices)
        } else {
            TurnEngine::resume_with_choice(&mut self.state, None, Some(indices.to_vec().into()))
        }
    }

    fn select_via_generated(&mut self, indices: &[usize]) -> Result<(), String> {
        let is_select_card = self
            .state
            .get_pending_choice()
            .is_some_and(|c| matches!(c, Choice::SelectCard { .. }));
        if !is_select_card {
            return Err("Not a SelectCard choice".into());
        }
        // Multi-index answers fall through to `resume_with_choice` in
        // `resume_indices` either way — reject before paying for a
        // full action generation that would just be discarded. (The
        // single-index arm keeps generation: it validates the indices
        // against the generated ChoiceSelect actions, which is test
        // integrity the fallback does not provide.)
        if indices.len() > 1 {
            return Err("Multi-index not supported via action path".into());
        }
        let actions = generate_possible_actions(&self.state);
        if indices.is_empty() {
            // Prefer the optional-cost skip; a count-0 "any number" prompt
            // deliberately has none (Q217: skip ≠ paid zero) and instead
            // offers a Done action carrying an empty selection.
            let action = actions
                .iter()
                .find(|a| a.action_type == ActionType::ChoiceSkip)
                .or_else(|| {
                    actions.iter().find(|a| {
                        a.action_type == ActionType::ChoiceSelect
                            && a.parameters
                                .as_ref()
                                .and_then(|p| p.card_indices.as_deref())
                                == Some(&[])
                    })
                })
                .ok_or("No skip action available")?;
            let p = action
                .parameters
                .as_ref()
                .ok_or("Skip action has no params")?;
            TurnEngine::resume_with_choice(&mut self.state, p.card_id, p.card_indices.clone())
        } else if indices.len() == 1 {
            let action = actions
                .iter()
                .find(|a| {
                    a.action_type == ActionType::ChoiceSelect
                        && a.parameters
                            .as_ref()
                            .and_then(|p| p.card_indices.as_deref())
                            == Some(indices)
                })
                .ok_or_else(|| {
                    format!(
                        "No ChoiceSelect action with card_indices={:?}. Available: {:?}",
                        indices,
                        actions
                            .iter()
                            .filter(|a| a.action_type == ActionType::ChoiceSelect)
                            .map(|a| a
                                .parameters
                                .as_ref()
                                .and_then(|p| p.card_indices.as_deref()))
                            .collect::<Vec<_>>()
                    )
                })?;
            let p = action.parameters.as_ref().ok_or("Action has no params")?;
            TurnEngine::resume_with_choice(&mut self.state, p.card_id, p.card_indices.clone())
        } else {
            Err("Multi-index not supported via action path".into())
        }
    }

    pub fn select_choice_option(&mut self, idx: usize) {
        self.resume_traced(
            Some(idx as i16),
            None,
            "select_choice_option failed",
        );
    }

    /// ONE traced-resume core for scalar answers: trace + resume + dump.
    /// Emits `A resume <selected_or_-> <indices_csv_or_->` carrying the exact
    /// `(card_id, card_indices)` pair handed to `TurnEngine::resume_with_choice`
    /// so the C runner can route it identically for `select_option` and
    /// `select_generated` (no unimplemented `selgen` op).
    fn resume_traced(
        &mut self,
        selected: Option<i16>,
        indices: Option<smallvec::SmallVec<[usize; 2]>>,
        expect_msg: &str,
    ) {
        super::progress();
        if self.trace.live() {
            let sel_s = selected
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string());
            let idx_s = match indices.as_deref() {
                None | Some([]) => "-".to_string(),
                Some(v) => v
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            };
            trace::emit_action(self, format!("A resume {} {}", sel_s, idx_s));
        }
        let r = TurnEngine::resume_with_choice(&mut self.state, selected, indices);
        trace::dump_state(self, &self.trace);
        if self.trace.live() {
            trace::emit_result(self, r.is_ok());
        }
        r.expect(expect_msg);
    }

    pub fn select_energy_from_zone(&mut self, count: usize) {
        let idxs: Vec<usize> = (0..count).collect();
        self.select_indices(&idxs);
    }

    pub fn select_waitroom_card_filtered(&mut self, card_id: i16) {
        let pending = self.get_pending_choice().clone();
        let (fi, zone) = match &pending {
            Choice::SelectCard { filtered_indices: Some(fi), zone, .. } => (fi.clone(), zone.clone()),
            _ => panic!(
                "select_waitroom_card_filtered: expected SelectCard with filtered_indices, got {:?}",
                pending
            ),
        };
        if zone != "discard" && zone != "waitroom" {
            panic!(
                "select_waitroom_card_filtered: expected discard zone, got '{}'",
                zone
            );
        }
        let pos = self
            .state
            .player1
            .waitroom
            .cards
            .iter()
            .position(|&c| c == card_id)
            .expect("Card not found in waitroom");
        let filtered_idx = fi
            .iter()
            .position(|&p| p == pos)
            .unwrap_or_else(|| panic!("Card not in filtered_indices: pos={} fi={:?}", pos, fi));
        self.select_indices(&[filtered_idx]);
    }

    fn is_any_number_choice(&self) -> bool {
        self.state.get_pending_choice().is_some_and(|c| {
            matches!(
                c,
                Choice::SelectCard {
                    count: 0,
                    allow_skip: true,
                    ..
                }
            )
        })
    }

    pub fn select_indices_sequential(&mut self, indices: &[usize]) {
        if indices.is_empty() || !self.is_any_number_choice() {
            self.select_indices(indices);
            return;
        }
        for (i, &idx) in indices.iter().enumerate() {
            self.select_indices(&[idx]);
            if i + 1 < indices.len() {
                assert!(
                    self.state.has_pending_choice(),
                    "Expected re-prompt after selecting index {} of {}",
                    i + 1,
                    indices.len()
                );
            }
        }
        if self.state.has_pending_choice() && self.is_any_number_choice() {
            self.select_indices(&[]);
        }
    }

    pub fn select_option(&mut self, option_index: i16) {
        self.resume_traced(
            Some(option_index),
            None,
            "select_option failed",
        );
    }

    pub fn generated_actions(&self) -> Vec<Action> {
        let pending = self.get_pending_choice();
        let all = generate_possible_actions(&self.state);
        match pending {
            Choice::SelectTarget { target, .. }
                if target == "position|destination" || target == "area_select" =>
            {
                all.into_iter()
                    .filter(|a| a.action_type == ActionType::ChoicePosition)
                    .collect()
            }
            _ => all,
        }
    }

    pub fn select_generated(&mut self, nth: usize) {
        let matching = self.generated_actions();
        assert!(
            nth < matching.len(),
            "select_generated({}): only {} generated actions",
            nth,
            matching.len(),
        );
        let action = &matching[nth];
        self.resume_traced(
            action.parameters.as_ref().and_then(|p| p.card_id),
            action
                .parameters
                .as_ref()
                .and_then(|p| p.card_indices.clone()),
            "select_generated failed",
        );
    }

    /// Assert that the currently pending prompt is one of the named kinds.
    ///
    /// This is the in-loop counterpart to `drain_choices_taking`: it lets a guard-
    /// based drain keep its exact answer (`select_indices(&[0])`, a fixed option,
    /// etc.) while *naming* the prompts it is answering, so an unexpected kind
    /// fails here instead of being swallowed by a fixed-index answer.
    pub fn assert_choice_kind(&self, allowed: &[&str]) {
        let ty = self
            .pending_choice_type()
            .unwrap_or_else(|| "Unknown".into());
        assert!(
            allowed.contains(&ty.as_str()),
            "assert_choice_kind: unexpected prompt {ty} (allowed: {allowed:?})\n{}",
            self.pending_choice_summary()
        );
    }

    pub fn drain_auto_ability_choices(&mut self) {
        if self.trace.live() {
            trace::emit_action(self, "A drain".to_string());
        }
        self.trace.set_quiet(true);
        while let Some(choice) = self.state.get_pending_choice() {
            match choice {
                Choice::SelectAutoAbility { .. } => {
                    // §4.6: a mandatory prompt must be answered with a real
                    // option; option 0 is the first standby ability offered.
                    self.select_option(0);
                }
                _ => break,
            }
        }
        self.trace.set_quiet(false);
        if self.trace.live() {
            trace::dump_state(self, &self.trace);
        }
    }

    pub fn drain_choices_strict(&mut self, allowed: &[&str], answer: &[usize]) {
        let mut drained = 0usize;
        while let Some(choice) = self.state.get_pending_choice() {
            drained += 1;
            assert!(
                drained <= 1000,
                "drain_choices_strict: exceeded 1000 prompts — non-terminating choice loop.\n{}",
                self.pending_choice_summary()
            );
            let ty = self
                .pending_choice_type()
                .unwrap_or_else(|| "Unknown".into());
            assert!(
                allowed.contains(&ty.as_str()),
                "drain_choices_strict: unexpected pending choice {} (allowed: {:?})\n{}",
                ty,
                allowed,
                self.dbg_choice_string()
            );
            match choice {
                Choice::SelectCard { .. } => {
                    self.select_indices(answer);
                }
                // §4.6: SelectAutoAbility is mandatory and answered with an
                // option index through `select_option`; an empty index list
                // is not a legal decline.
                Choice::SelectAutoAbility { .. } => {
                    self.select_option(answer.first().copied().unwrap_or(0) as i16);
                }
                _ => panic!(
                    "drain_choices_strict: no auto-answer for {}; answer this prompt explicitly in the test",
                    ty
                ),
            }
        }
    }

    /// Both pending-choice sources in one view: the live queue choice first,
    /// else the serialized JSON fallback. Every inspector below reads
    /// through this instead of repeating the two-source fallback chain.
    fn pending_choice_view(&self) -> PendingChoiceView<'_> {
        if let Some(choice) = self.state.ability_queue.is_waiting_for_choice() {
            PendingChoiceView::Live(choice)
        } else if let Some(pc) = self.state.get_pending_choice_json() {
            PendingChoiceView::Json(pc)
        } else {
            PendingChoiceView::None
        }
    }

    fn dbg_choice_string(&self) -> String {
        match self.pending_choice_view() {
            PendingChoiceView::Live(choice) => format!("{:#?}", choice),
            PendingChoiceView::Json(pc) => format!("{}", pc),
            PendingChoiceView::None => "(none)".into(),
        }
    }

    pub fn pending_choice_type(&self) -> Option<String> {
        match self.pending_choice_view() {
            PendingChoiceView::Live(choice) => Some(choice_type(choice).to_string()),
            PendingChoiceView::Json(pc) => Some(
                pc["choice_type"].as_str().unwrap_or("Unknown")
                .to_string(),
            ),
            PendingChoiceView::None => None,
        }
    }

    pub fn pending_choice_count(&self) -> usize {
        match self.pending_choice_view() {
            PendingChoiceView::Live(Choice::SelectCard { count, .. }) => *count,
            PendingChoiceView::Live(_) => 0,
            PendingChoiceView::Json(pc) => pc["count"].as_u64().map_or(0, |c| c as usize),
            PendingChoiceView::None => 0,
        }
    }

    pub fn pending_choice_filtered_indices(&self) -> Vec<usize> {
        match self.pending_choice_view() {
            PendingChoiceView::Live(Choice::SelectCard {
                filtered_indices: Some(v),
                ..
            }) => v.clone(),
            PendingChoiceView::Json(pc) => pc["filtered_indices"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64().map(|u| u as usize))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn dbg_choice(&self) {
        match self.pending_choice_view() {
            PendingChoiceView::Live(choice) => eprintln!("[CHOICE] {:?}", choice),
            PendingChoiceView::Json(pc) => eprintln!("[CHOICE] (json) {:?}", pc),
            PendingChoiceView::None => eprintln!("[CHOICE] none"),
        }
    }

    /// The number of CANDIDATES the player may actually pick from.
    ///
    /// **Do not confuse this with [`Self::pending_choice_count`].** For a
    /// `SelectCard` the engine sets `count` to `max_select`, i.e.
    /// `min(requested_count, matching_count)`
    /// (`engine/src/ability/effects/look.rs:110,154-176`). So for a 「1枚」 look
    /// `pending_choice_count()` returns **1 whether one card or five qualify** — it
    /// cannot detect a dropped group or property filter. An assertion of the form
    /// `pending_choice_count() == 1` paired with a comment like "dropping either
    /// filter would offer 2 or 3" is therefore unfounded.
    ///
    /// The candidate count lives in `filtered_indices`, and this returns its length
    /// (mirroring `GameState::choice_option_count`,
    /// `engine/src/core/game_state/mod.rs:1355-1363`). `None` means the prompt is
    /// unfiltered, in which case every card in the zone is a candidate and `None`
    /// is returned rather than a fabricated number.
    ///
    /// Note also that `pending_selection_cards()` is NOT the answer either: when
    /// `filtered_indices` is set, `selection_cards` deliberately lists **all**
    /// looked-at cards so the UI can grey the non-matching ones
    /// (`engine/src/core/game_state/abilities.rs:2584-2588`).
    pub fn pending_choice_option_count(&self) -> Option<usize> {
        match self.pending_choice_view() {
            PendingChoiceView::Live(Choice::SelectCard {
                filtered_indices, ..
            }) => filtered_indices.as_ref().map(|v| v.len()),
            PendingChoiceView::Live(_) => None,
            PendingChoiceView::Json(_) | PendingChoiceView::None => None,
        }
    }

    pub fn pending_choice_summary(&self) -> String {
        match self.pending_choice_view() {
            PendingChoiceView::Live(choice) => match choice {
                Choice::SelectCard {
                    zone, card_type, count, allow_skip, group, filtered_indices, ..
                } => format!(
                    "SelectCard zone={} count={} allow_skip={} card_type={:?} group={:?} options={:?}",
                    zone, count, allow_skip, card_type, group,
                    filtered_indices.as_ref().map(|v| v.len())
                ),
                Choice::SelectTarget { target, .. } => format!("SelectTarget target={}", target),
                _ => choice_type(choice).to_string(),
            },
            PendingChoiceView::Json(pc) => format!("(json) {}", pc),
            PendingChoiceView::None => "none".to_string(),
        }
    }
}

/// See `TestGame::pending_choice_view`: live queue choice, JSON fallback, or absent.
enum PendingChoiceView<'a> {
    Live(&'a Choice),
    Json(serde_json::Value),
    None,
}
