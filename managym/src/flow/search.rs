// search.rs
// Determinized-search primitives on Game: hidden-information resampling and
// uniformly-random playouts to terminal. Used by flat Monte Carlo search.

use std::collections::BTreeSet;

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::flow::view::View;
use crate::{
    agent::action::{ActionSpace, ActionSpaceKind, AgentError},
    flow::{
        decision::{Decision, ResolutionRef, RootCompletion, SelectionDomain, SpendCompletion},
        game::{Game, PendingChoice},
        proposed_event::LibraryDeparture,
        selection_sampling::HiddenCommitments,
    },
    known_decklist::SamplingExhausted,
    state::{
        game_object::{ObjectId, PlayerId},
        zone::ZoneType,
    },
};

#[derive(Debug)]
pub enum DeterminizeError {
    Agent(AgentError),
    Exhausted(SamplingExhausted),
}

impl From<AgentError> for DeterminizeError {
    fn from(error: AgentError) -> Self {
        Self::Agent(error)
    }
}

impl From<DeterminizeError> for AgentError {
    fn from(error: DeterminizeError) -> Self {
        match error {
            DeterminizeError::Agent(error) => error,
            DeterminizeError::Exhausted(error) => Self(error.to_string()),
        }
    }
}

/// SplitMix64-style mix of two u64s into a stream-independent sub-seed.
pub fn mix_seed(a: u64, b: u64) -> u64 {
    let mut z = a
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(b)
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Game {
    /// Replace the game RNG with a fresh seeded stream (for reproducible
    /// playouts from cloned states).
    pub fn reseed(&mut self, seed: u64) {
        *self.state.rng_mut() = ChaCha8Rng::seed_from_u64(seed);
    }

    /// Shuffle only unobserved, uncommitted positions, in native seat order.
    /// Zone swaps retain exact appearances and leave the future rules RNG alone.
    pub fn shuffle_unseen_libraries(&mut self, seed: u64) {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let fixed = self.pending_library_objects();
        let visible_tops = self.library_top_access();
        for owner in [PlayerId(0), PlayerId(1)] {
            let knowledge = &self.state.knowledge.known_library[owner.0];
            let library = self.state.zones.zone_objects(ZoneType::Library, owner);
            let slots: Vec<_> = library
                .iter()
                .enumerate()
                .filter_map(|(index, object)| {
                    let rank = library.len() - 1 - index;
                    let pinned = (rank == 0
                        && visible_tops[owner.0] != super::statics::LibraryTopAccess::Hidden)
                        || knowledge.public.contains_key(&rank)
                        || knowledge.own.contains_key(&rank)
                        || knowledge
                            .opponent
                            .as_ref()
                            .is_some_and(|seen| seen.contains_key(&rank))
                        || self.state.knowledge.library_order_pins[owner.0].contains(object)
                        || fixed.contains(object);
                    (!pinned).then_some(index)
                })
                .collect();
            for i in (1..slots.len()).rev() {
                let j = rng.gen_range(0..=i);
                self.state.swap_library(owner, slots[i], slots[j]);
            }
        }
    }

    /// Pending instructions retain exact objects. A search over a library
    /// also retains the entire order presented to its chooser.
    fn pending_library_objects(&self) -> BTreeSet<ObjectId> {
        let mut fixed: BTreeSet<_> = self.pending_movers().into_iter().collect();
        fixed.extend(self.captured_bindings().map(|binding| binding.object));
        if let Some(suspended) = &self.state.suspended_decision {
            for part in suspended.continuation() {
                match part {
                    ResolutionRef::Frame(frame) => fixed.extend(&frame.scope().selected),
                    ResolutionRef::Decision(decision) => {
                        fixed.extend(decision.revealed_objects());
                        if let Some((_, inspected)) = decision.library_inspection() {
                            fixed.extend(inspected);
                        }
                        let searched = match decision {
                            Decision::SearchNamed { owner, .. } => Some(*owner),
                            Decision::SelectObjects {
                                from,
                                candidates,
                                selected,
                                ..
                            } => {
                                fixed.extend(candidates);
                                fixed.extend(selected);
                                from.as_ref()
                                    .and_then(SelectionDomain::library_zone)
                                    .map(|s| s.owner)
                            }
                            _ => None,
                        };
                        if let Some(owner) = searched {
                            fixed.extend(self.library_from_top(owner));
                        }
                    }
                }
            }
        }
        fixed
    }

    /// Sample one world consistent with `perspective`'s observation.
    ///
    /// Resample the opponent's residual unknown hand and both library orders.
    /// Requires an open opponent decklist or a deck hypothesis for this
    /// viewer. Outside sideboard copies never enter the pool. Accordingly:
    /// - public known-hand definition counts are reserved;
    /// - viewer-known library positions reserve distinct definition witnesses;
    ///   only the remaining order is shuffled, for both players.
    ///
    /// - face-down exile slots hidden from `perspective` (the opponent's
    ///   foretold cards, either player's unviewable Flameshape cards) are
    ///   drawn from their owner's unseen pool. Foretold slots draw uniformly
    ///   from cards with foretell, and face-down spells and permanents that
    ///   were cast from cards with morph. Other face-down slots, hidden manifests,
    ///   the unknown hand and the library draw uniformly from the remainder.
    ///
    /// Public facts and own choices are preserved; opponent private choices refresh.
    pub fn determinize(&mut self, perspective: PlayerId, seed: u64) -> Result<(), AgentError> {
        self.determinize_checked(perspective, seed)
            .map_err(AgentError::from)
    }

    pub(crate) fn determinize_checked(
        &mut self,
        perspective: PlayerId,
        seed: u64,
    ) -> Result<(), DeterminizeError> {
        self.require_sampling_authority(perspective)?;
        let view = self.view_for_seat(perspective);
        view.require_sampleable_prompt()?;
        let commitments = view.hidden_commitments();
        self.determinize_with_commitments(perspective, &commitments, seed)
            .map_err(DeterminizeError::Exhausted)
    }

    pub(crate) fn determinize_with_commitments(
        &mut self,
        perspective: PlayerId,
        commitments: &HiddenCommitments,
        seed: u64,
    ) -> Result<(), SamplingExhausted> {
        // Ordinary priority/search roots pay no extra rollback clone.
        let original = commitments.constrains().then(|| self.rollback_snapshot());
        for attempt in 0..64 {
            if attempt > 0 {
                *self = original
                    .as_ref()
                    .expect("constrained selection")
                    .rollback_snapshot();
            }
            let sample_seed = if attempt == 0 {
                seed
            } else {
                mix_seed(seed, attempt)
            };
            self.determinize_zones(perspective, commitments, sample_seed)?;
            self.rebind_announced_library_tops();
            let mut rng = ChaCha8Rng::seed_from_u64(mix_seed(sample_seed, 241));
            if self.rebind_commitments(commitments, &mut rng) {
                self.refresh_sampled_library_knowledge(perspective);
                self.refresh_visible_library_tops();
                self.assert_library_knowledge();
                self.refresh_sampled_decision(perspective);
                return Ok(());
            }
        }
        *self = original.expect("constrained selection");
        Err(SamplingExhausted)
    }

    fn determinize_zones(
        &mut self,
        perspective: PlayerId,
        commitments: &HiddenCommitments,
        seed: u64,
    ) -> Result<(), SamplingExhausted> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let opponent = PlayerId((perspective.0 + 1) % 2);
        assert!(self.may_sample(perspective));
        self.sample_hidden_zones(opponent, commitments, &mut rng);
        self.sample_hidden_zones(perspective, commitments, &mut rng);
        self.resample_hidden_secret_choices(perspective, seed)
    }

    pub(crate) fn resample_hidden_secret_choices(
        &mut self,
        perspective: PlayerId,
        seed: u64,
    ) -> Result<(), SamplingExhausted> {
        let mut rng = None;
        for i in 0..self.state.knowledge.secret_choices.len() {
            let choice = &self.state.knowledge.secret_choices[i];
            if self.view_for_seat(perspective).shares(choice.chooser) {
                continue;
            }
            let (object, chooser, kind) = (choice.object, choice.chooser, choice.kind.clone());
            let decision = super::proposed_event::EntryQuestion {
                object: None,
                kind: kind.clone(),
            }
            .decision(self, chooser);
            let rng = rng.get_or_insert_with(|| ChaCha8Rng::seed_from_u64(mix_seed(seed, 242)));
            let value = self
                .sample_choice(chooser, &kind, decision, |_, rows| rng.gen_range(rows))
                .ok_or(SamplingExhausted)?;
            self.state.set_secret_choice(super::SecretChoice {
                object,
                chooser,
                kind,
                value: value.into(),
            });
        }
        Ok(())
    }

    /// Sample one owner's hand, library and face-down slots for this viewer.
    pub(crate) fn sample_hidden_zones(
        &mut self,
        owner: PlayerId,
        commitments: &HiddenCommitments,
        rng: &mut impl Rng,
    ) {
        let view = self.view_for_seat(commitments.viewer);
        let slots = view.hidden_slots(owner, commitments);
        let known_hand = view.sees_entire_hand(owner);
        let library_only = known_hand && slots.len() == 0;
        if library_only
            && self.state.suspended_decision.is_none()
            && view.library_facts(owner).is_empty()
        {
            self.state.shuffle_library_canonical(owner, rng);
            return;
        }

        let mut pool = self
            .state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .to_vec();
        // A library-only shuffle already keeps every pinned card in its zone.
        let mut pinned = Vec::new();
        if !library_only {
            pinned = commitments.pinned_library_objects(self, owner);
            if !pinned.is_empty() {
                pool.retain(|object| !pinned.contains(object));
            }
        }
        pool.extend(slots.cards());
        let hand = self.state.zones.zone_objects(ZoneType::Hand, owner);
        let hand_size = hand.len();
        let mut known = if known_hand {
            hand.to_vec()
        } else {
            // A transient token in hand is never a hidden card: it stays put.
            let objects = hand.iter().copied();
            pool.extend(objects.clone().filter(|&id| self.state[id].is_card()));
            let mut known = self.reserve_known_hand(owner, commitments, &mut pool);
            known.extend(objects.filter(|&id| !self.state[id].is_card()));
            known
        };
        let mut reserved = view
            .reserve_library_facts(owner, &mut pool, commitments)
            .expect("known hand and library have distinct witnesses");
        slots.shuffle_pool(self, &mut pool, rng);
        let deal = slots
            .draw(self, &mut pool, rng)
            .expect("hidden slots draw from their own pool");
        slots.apply(self, owner, deal, &mut pool, &mut known, &mut reserved);
        known.extend(pool.drain(..hand_size - known.len()));
        let library = Self::place_library_facts(pool, pinned, reserved, rng)
            .expect("valid known library positions");
        self.state.reassign_hidden(owner, known, library);
    }

    fn refresh_sampled_decision(&mut self, perspective: PlayerId) {
        let opponent = PlayerId(1 - perspective.0);
        // An opponent's hidden hand can change under resampling. Rebuild
        // private choices from that sampled authority, never keep old hand IDs.
        let refresh = self
            .state
            .suspended_decision
            .as_ref()
            .is_some_and(|suspended| {
                matches!(suspended.decision, Decision::DiscardFromRevealedHand { .. })
                    || suspended.decision.player() == opponent
                        && matches!(
                            suspended.decision,
                            Decision::SelectObjects { .. }
                                | Decision::Scry { .. }
                                | Decision::ManifestDread { .. }
                                | Decision::PartitionPiles { .. }
                                | Decision::Surveil { .. }
                                | Decision::OrderLibrary { .. }
                                | Decision::Learn { .. }
                                | Decision::Discard { .. }
                                | Decision::SearchNamed { .. }
                                | Decision::CastDuringResolution { .. }
                        )
            });
        let priority = self.action_space().is_some_and(|space| {
            space.kind == ActionSpaceKind::Priority
                && space
                    .actions
                    .first()
                    .is_some_and(|a| a.player() == opponent)
                && !self.view_for_seat(perspective).shares(opponent)
        });
        let space = if self.state.opening().is_some() {
            self.opening_actions()
        } else if refresh {
            self.suspended_decision_action_space()
        } else if priority {
            Some(self.priority_action_space(opponent))
        } else {
            None
        };
        let opponent_chooses = !self.is_game_over()
            && self.action_space().and_then(|current| current.player) == Some(opponent);
        if let Some(space) = space {
            let (space, aliases) = self.fold_action_space(space);
            // Comparing against private offers must never affect the revision
            // a non-acting viewer sees.
            if opponent_chooses
                || !self.action_space().is_some_and(|current| {
                    current.kind == space.kind
                        && current.actions == space.actions
                        && current.focus == space.focus
                })
            {
                self.publish_folded_action_space(space, aliases);
            } else if let Some(decision) = self.published_decision.as_mut() {
                if decision.aliases != aliases {
                    std::sync::Arc::make_mut(decision).aliases = aliases;
                }
            }
        } else if opponent_chooses {
            self.assert_library_knowledge();
            self.decision_epoch = self
                .decision_epoch
                .checked_add(1)
                .expect("decision epoch exhausted");
            let player = self
                .published_decision
                .as_ref()
                .expect("active chooser")
                .space
                .actions
                .first()
                .map(|action| action.player())
                .map(|player| self.decision_controller(player));
            self.remember_player_information(self.state.suspended_decision.is_some());
            if let Some(decision) = self.published_decision.as_mut() {
                if decision.space.player != player {
                    std::sync::Arc::make_mut(decision).space.player = player;
                }
            }
        }
    }

    /// Whether the viewer has deck evidence and can see every command-zone card.
    pub fn may_sample(&self, viewer: PlayerId) -> bool {
        self.require_sampling_authority(viewer).is_ok()
    }

    /// Require a disclosed or hypothesized deck and visible command-zone choices.
    pub fn require_sampling_authority(&self, viewer: PlayerId) -> Result<(), AgentError> {
        sampling_viewer(
            self.state.players.len(),
            self.state.disclosure,
            self.hypothesized_for,
            viewer.0,
        )?;
        self.view_for_seat(viewer).require_visible_non_deck_inputs()
    }

    /// Remove canonical witnesses for known hand counts, reserving exact
    /// committed hand objects before choosing copies by definition.
    pub(crate) fn reserve_known_hand(
        &self,
        player: PlayerId,
        commitments: &HiddenCommitments,
        pool: &mut Vec<ObjectId>,
    ) -> Vec<ObjectId> {
        pool.sort_unstable_by_key(|object| object.slot());
        let mut counts = self.state.knowledge.known_hand[player.0].clone();
        let mut known: Vec<_> = pool
            .extract_if(.., |object| {
                commitments.pins(*object)
                    && self.state.zones.contains(*object, ZoneType::Hand, player)
            })
            .collect();
        for object in &known {
            if let Some(count) = counts.get_mut(&self.state[*object].definition_id) {
                *count = count.saturating_sub(1);
            }
        }
        known.extend(pool.extract_if(.., |object| {
            let definition = self.state[*object].retained_base().0;
            if let Some(count) = counts.get_mut(&definition).filter(|count| **count > 0) {
                *count -= 1;
                return true;
            }
            false
        }));
        assert!(
            counts.values().all(|count| *count == 0),
            "known hand must be available in unseen pool"
        );
        assert!(
            known.len() <= self.state.zones.size(ZoneType::Hand, player),
            "known hand exceeds hand size"
        );
        known
    }

    pub(crate) fn refresh_priority_actions(&mut self, player: PlayerId) {
        self.publish_action_space(self.priority_action_space(player));
    }

    pub(crate) fn priority_action_space(&self, player: PlayerId) -> ActionSpace {
        ActionSpace::priority(player, self.compute_player_actions(player))
    }

    /// Inspection lists describe an ordered prefix. Revealed search selections
    /// describe membership only and must never be repositioned as a prefix.
    pub(crate) fn repin_library_inspections(&mut self, viewer: PlayerId) {
        let Some(suspended) = &self.state.suspended_decision else {
            return;
        };
        let view = self.view_for_seat(viewer);
        let inspections: Vec<_> = suspended
            .decisions()
            .filter_map(Decision::library_inspection)
            .filter(|(owner, _)| {
                !view.shares(*owner) && !view.inspects_zone(*owner, ZoneType::Library)
            })
            .map(|(owner, objects)| (owner, objects.to_vec()))
            .collect();
        for (owner, objects) in inspections {
            // This is constrained sampling placement, preserving the facts
            // already checked while binding each inspection slot.
            for object in objects.iter().rev() {
                self.state.reposition_library(owner, *object, usize::MAX);
            }
        }
    }

    /// Return the winner and whether the private playout reached its step cap.
    pub(crate) fn action_playout(
        &self,
        action: usize,
        seed: u64,
        max_steps: usize,
    ) -> Result<(Option<usize>, bool), AgentError> {
        let mut sim = self.fork_unobserved();
        sim.reseed(seed);
        sim.step(action)?;
        let mut hit_cap = false;
        let winner = sim.random_playout(max_steps, Some(&mut hit_cap))?;
        Ok((winner, hit_cap))
    }

    /// Play both sides uniformly-random-legal to terminal.
    ///
    /// Returns `Ok(Some(winner_index))` on a decided game, `Ok(None)` if the
    /// game is a draw or `max_steps` was reached without termination.
    /// `hit_cap` (when provided) is set to true only in the cap case.
    pub fn random_playout(
        &mut self,
        max_steps: usize,
        hit_cap: Option<&mut bool>,
    ) -> Result<Option<usize>, AgentError> {
        let mut steps = 0usize;
        while !self.is_game_over() {
            if steps >= max_steps {
                if let Some(flag) = hit_cap {
                    *flag = true;
                }
                return Ok(None);
            }
            let action_count = self.action_space().map_or(0, |space| space.actions.len());
            if action_count == 0 {
                return Err(AgentError("random_playout: empty action space".to_string()));
            }
            let index = self.state.rng_mut().gen_range(0..action_count);
            self.step(index)?;
            steps += 1;
        }
        Ok(self.winner_index())
    }
}

pub(crate) fn sampling_viewer(
    player_count: usize,
    disclosure: crate::state::player::DecklistDisclosure,
    hypothesized_for: crate::known_decklist::HypothesisSeat,
    viewer: usize,
) -> Result<PlayerId, AgentError> {
    if viewer >= player_count {
        return Err(AgentError(format!(
            "determinize: perspective {viewer} out of range"
        )));
    }
    let seat = PlayerId(viewer);
    if !disclosure.is_open() && !hypothesized_for.matches(seat) {
        return Err(AgentError(format!(
            "decklist closed: player {viewer} cannot sample the opponent's hidden cards"
        )));
    }
    Ok(seat)
}

impl View<'_> {
    pub(crate) fn require_visible_non_deck_inputs(&self) -> Result<(), AgentError> {
        if self
            .game
            .state
            .sealed_packs()
            .is_some_and(|packs| packs.has_unopened_literal_packs())
        {
            return Err(AgentError(
                "cannot sample with unopened literal packs".into(),
            ));
        }
        // Conspiracies and their secret names are outside the deck hypothesis
        // (CR 315.1–315.3, 702.106a–c, 702.106e).
        for seat in [PlayerId(0), PlayerId(1)] {
            for &object in self
                .game
                .state
                .zones
                .zone_objects(ZoneType::Command, seat)
                .iter()
            {
                if !self.command_visible(object) {
                    return Err(AgentError(
                        "cannot sample while an opponent has a hidden command-zone card".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn require_sampleable_prompt(&self) -> Result<(), AgentError> {
        let opponent = PlayerId(1 - self.viewer.0);
        let private_choices = !self.shares(opponent);
        let casting_or_activating =
            || AgentError("cannot sample while the opponent is casting or activating".into());
        if private_choices
            && self.game.pending_choice.as_ref().map(PendingChoice::player) == Some(opponent)
        {
            return Err(casting_or_activating());
        }
        let mut pinned = None;
        for part in self
            .game
            .state
            .suspended_decision
            .iter()
            .chain(self.game.state.cast_caller.as_deref())
            .flat_map(|suspended| suspended.continuation())
        {
            match part {
                ResolutionRef::Decision(Decision::ManaSpend {
                    player, completion, ..
                }) if private_choices && *player == opponent => match completion.as_ref() {
                    SpendCompletion::Announced(_) => return Err(casting_or_activating()),
                    SpendCompletion::Plot(_) => {
                        return Err(AgentError(
                            "cannot sample while the opponent is plotting".into(),
                        ));
                    }
                    SpendCompletion::Suspend(_) => {
                        return Err(AgentError(
                            "cannot sample while the opponent is suspending".into(),
                        ));
                    }
                    SpendCompletion::Foretell(_) => {
                        return Err(AgentError(
                            "cannot sample while the opponent is foretelling".into(),
                        ));
                    }
                    _ => {}
                },
                ResolutionRef::Frame(frame) => {
                    let retains_payment = frame.callers.is_empty()
                        && match frame.root {
                            RootCompletion::CostStep { .. } => frame.actor == opponent,
                            RootCompletion::Paid { player, .. } => *player == opponent,
                            RootCompletion::Activated { ability, .. } => {
                                ability.controller == opponent
                            }
                            _ => false,
                        };
                    if private_choices && retains_payment {
                        return Err(casting_or_activating());
                    }
                    // An evaluated hidden move can retain a replacement or a
                    // position that rebinding its source-zone slot cannot preserve.
                    if frame.batch.as_ref().is_some_and(|batch| {
                        batch.evaluated_movers().any(|(object, from, _, entry)| {
                            let hidden = match from {
                                ZoneType::Hand => private_choices,
                                ZoneType::Library => true,
                                ZoneType::Exile => self.hides_exiled_card(object),
                                _ => false,
                            };
                            hidden
                                && (!entry.is_face_down()
                                    || entry.library_departure == LibraryDeparture::Inspected
                                    || from == ZoneType::Exile)
                                && self.game.state.zones.contains(object, from, opponent)
                                && pinned
                                    .get_or_insert_with(|| self.pinned_objects())
                                    .binary_search(&object)
                                    .is_err()
                        })
                    }) {
                        return Err(AgentError(
                            "cannot sample while an unseen opponent card move is resolving replacements"
                                .into(),
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
