//! Viewer-safe explanation of the existing one-action decision seam.
//!
//! `Game::decision_context` reads the engine's pending holders; it never stores
//! a second payment transaction or changes legality. These facts summarize the
//! acting player's already-observed actions and current legal decision, read
//! from the same [`crate::decision_view`] holder the built-in heuristic uses;
//! the frozen semantic observation/digest contract stays intact.

use crate::flow::decision_group::LibraryEnd as OrderedEnd;
use crate::flow::play::CastCostPrompt;
use crate::flow::view::View;
use crate::state::permission::PlayCost;
use crate::{
    agent::{
        ability_description::{
            conditional_spell_modes, cost_description, effects_description,
            flash_surcharge_description, payment_description, predicate_description,
        },
        action::AgentError,
        continuation::hybrid_codes,
        effect_execution::{contribution_phrase, spent_mana_phrase},
        observation::spell_profile_code,
    },
    decision_view::{DecisionHolder, ProgramHolder, VisibleReference},
    experience::{
        DecisionContextView, DecisionObjectView, DecisionTargetView, KeepTargetView,
        ManaProgressView, OfferSubjectView, PaidView, RequiredNullable, RetargetSubjectView,
        RetargetView, StackRenderId, SubjectRef,
    },
    flow::{
        decision::{Decision, DecisionKind, PaymentXKind},
        game::{Game, PendingChoice},
        payment::CostComponent,
        retarget::Retargeted,
    },
    state::{
        card::{AdditionalCost, AlternativeCost, SpellProfile},
        game_object::{ObjectId, PlayerId, Target},
        mana::ManaCost,
        payment::{PaidWith, Toward},
        stack_object::StackObject,
    },
};

fn cost_symbols(cost: &ManaCost) -> String {
    mana_symbols(
        cost.cost.map(u32::from),
        &hybrid_codes(cost),
        cost.phyrexian,
        cost.phyrexian_any,
        cost.any_mana,
    )
}

fn mana_symbols(
    amounts: [u32; 7],
    hybrids: &[[u8; 2]],
    phyrexian: [u8; 5],
    phyrexian_any: u8,
    any_mana: u8,
) -> String {
    let mut symbols = String::new();
    let colors = ["W", "U", "B", "R", "G", "C", "2"];
    let generic = amounts[6] - u32::from(any_mana);
    if generic != 0 {
        symbols.push_str(&format!("{{{generic}}}"));
    }
    for (amount, symbol) in amounts[..6].iter().zip(colors) {
        for _ in 0..*amount {
            symbols.push_str(&format!("{{{symbol}}}"));
        }
    }
    for &[a, b] in hybrids {
        symbols.push_str(&format!(
            "{{{}/{}}}",
            colors[a as usize], colors[b as usize]
        ));
    }
    symbols.push_str(&"{Any}".repeat(usize::from(any_mana)));
    crate::agent::ability_description::append_phyrexian_symbols(
        &mut symbols,
        phyrexian,
        phyrexian_any,
    );
    if symbols.is_empty() {
        symbols.push_str("{0}");
    }
    symbols
}

impl Game {
    fn decision_object(&self, object: ObjectId) -> Option<DecisionObjectView> {
        self.state.live(object)?;
        let identity = self.observed_identity(object)?;
        let display_id = identity.reference.entity.0;
        Some(DecisionObjectView {
            entity_id: identity.visible_slot.unwrap_or(display_id),
            subject: SubjectRef::Object {
                id: identity.reference.into(),
            },
            display_id,
            label: self.observed_object_name(object),
        })
    }

    /// What `viewer` can see now of an object that paid toward a cost: the
    /// appearance that paid, or the one it became by its one move since (the
    /// exiled or discarded card).
    fn paid_object(&self, paid: ObjectId, visible: &View<'_>) -> Option<DecisionObjectView> {
        let now = if self.state.live(paid).is_some() {
            paid
        } else {
            self.state.zones.successor(paid)?
        };
        visible.reference(now).object?;
        self.decision_object(now)
    }

    fn decision_player(&self, player: PlayerId) -> DecisionObjectView {
        let id = self.state.players[player.0].id.0;
        DecisionObjectView {
            entity_id: id,
            subject: SubjectRef::Player {
                id: crate::experience::PlayerId(player.0 as u8),
            },
            display_id: id,
            label: format!("Seat {}", player.0 + 1),
        }
    }

    fn decision_target(&self, target: Target, visible: &View<'_>) -> Option<DecisionObjectView> {
        let visible = visible.target(target);
        if let Some(entry) = visible.stack {
            return Some(self.decision_stack_entry(entry));
        }
        if let Some(player) = visible.reference.player {
            return Some(self.decision_player(PlayerId(player)));
        }
        visible.reference.object?;
        match target {
            Target::Permanent(permanent) => self.decision_object(self.permanent_object(permanent)?),
            Target::GraveyardCard(object) | Target::ExiledCard(object) => {
                self.decision_object(object)
            }
            _ => None,
        }
    }

    /// The miracle cost of the card the pending decision asks to reveal.
    pub(crate) fn pending_miracle_cost(&self) -> Option<&ManaCost> {
        match &self.state.suspended_decision.as_ref()?.decision {
            Decision::Payment(progress) => progress.miracle_cost(),
            _ => None,
        }
    }

    pub(crate) fn stack_decision_label(&self, stacked: &StackObject) -> String {
        match stacked {
            StackObject::Spell(spell) => self.state[spell.object].name.to_string(),
            ability => match ability.source_object() {
                Some(source) => format!("Ability of {}", self.observed_object_name(source)),
                None => "Player ability".to_string(),
            },
        }
    }

    fn decision_stack_entry(&self, stacked: &StackObject) -> DecisionObjectView {
        let id = stacked.id().0;
        DecisionObjectView {
            entity_id: id,
            subject: SubjectRef::Stack {
                id: StackRenderId(id.into()),
            },
            display_id: id,
            label: self.stack_decision_label(stacked),
        }
    }

    fn retarget_subject(&self, object: &Retargeted, visible: &View<'_>) -> RetargetSubjectView {
        match object {
            Retargeted::Stack(target) => {
                let stacked = visible
                    .target(*target)
                    .stack
                    .expect("a pending target change has a live stack entry");
                RetargetSubjectView::Stack {
                    id: StackRenderId(stacked.id().0.into()),
                    label: self.stack_decision_label(stacked),
                }
            }
            Retargeted::Copy(copy) => RetargetSubjectView::Copy {
                label: copy.face.as_ref().map_or_else(
                    || self.stack_decision_label(&copy.stacked),
                    |face| face.name.to_string(),
                ),
                original: visible
                    .target(copy.original())
                    .stack
                    .map(|entry| StackRenderId(entry.id().0.into())),
            },
        }
    }

    /// Exact subjects for each one-action offer, in native offer order.
    /// Only already-visible focus objects are eligible for this projection.
    pub fn decision_offer_subjects(&self, viewer: PlayerId) -> Vec<Vec<OfferSubjectView>> {
        let Ok(visible) = self.view(viewer) else {
            return Vec::new();
        };
        self.try_decision_offer_subjects(&visible)
            .expect("valid decision offer subjects")
    }

    pub(crate) fn try_decision_offer_subjects(
        &self,
        visible: &View<'_>,
    ) -> Result<Vec<Vec<OfferSubjectView>>, AgentError> {
        use crate::agent::{action::Action, observation::Observation};
        let Some(space) = self.action_space() else {
            return Ok(Vec::new());
        };
        if space.player != Some(visible.viewer) {
            return Ok(Vec::new());
        }
        let pending = self.state.suspended_decision.as_ref().map(|s| &s.decision);
        let mut observation: Option<Observation> = None;
        let mut subjects = Vec::with_capacity(space.actions.len());
        for action in &space.actions {
            let target = match (action, pending) {
                (Action::ChooseTarget { target, .. }, _) => Some(Some(*target)),
                (Action::Decline { .. }, Some(Decision::Retarget { object, chosen, .. })) => {
                    Some(self.inherited_target(object, chosen.len()))
                }
                _ => None,
            };
            if let Some(target) = target {
                subjects.push(
                    target
                        .and_then(|target| self.decision_target(target, visible))
                        .into_iter()
                        .map(|object| OfferSubjectView {
                            role: "target".into(),
                            object,
                        })
                        .collect(),
                );
                continue;
            }
            let mut action_subjects = Vec::new();
            for (index, id) in Observation::action_focus(visible, action)
                .iter()
                .enumerate()
            {
                let object = if let Some(player) = self
                    .state
                    .players
                    .iter()
                    .position(|player| player.id == *id)
                {
                    Some(self.decision_player(PlayerId(player)))
                } else if let Some((permanent, _)) =
                    self.state
                        .permanents
                        .iter()
                        .enumerate()
                        .find(|(_, permanent)| {
                            permanent
                                .as_ref()
                                .is_some_and(|permanent| permanent.id == *id)
                        })
                {
                    self.decision_target(
                        Target::Permanent(crate::state::game_object::PermanentId(permanent)),
                        visible,
                    )
                } else {
                    if observation.is_none() {
                        observation = Some(Observation::try_board(visible)?);
                    }
                    observation
                        .as_ref()
                        .expect("initialized observation")
                        .object_records()
                        .find(|card| card.id == id.0 as i32)
                        .and_then(|_| {
                            self.state
                                .latest_objects()
                                .find(|(_, object)| object.id == *id)
                                .and_then(|(object, _)| self.decision_object(object))
                        })
                };
                let Some(object) = object else {
                    continue;
                };
                let role = match action {
                    Action::PlayLand { .. }
                    | Action::CastSpell { .. }
                    | Action::ActivateAbility { .. }
                    | Action::ActivateCardAbility { .. }
                    | Action::TurnFaceUp { .. }
                    | Action::UnlockDoor { .. }
                    | Action::LockDoor { .. }
                    | Action::TakeCompanion { .. }
                    | Action::Foretell { .. }
                    | Action::Plot { .. }
                    | Action::Suspend { .. } => "source",
                    Action::DeclareAttacker {
                        attack: Some(_), ..
                    } if index == 0 => "source",
                    Action::DeclareAttacker {
                        attack: Some(_), ..
                    } => "target",
                    Action::DeclareBlocker { .. } if index > 0 => "target",
                    _ => "choice",
                };
                action_subjects.push(OfferSubjectView {
                    role: role.into(),
                    object,
                });
            }
            subjects.push(action_subjects);
        }
        Ok(subjects)
    }

    /// Viewer-safe live in-zone folded copies for each one-action offer, in
    /// native offer order. Objects hidden from `viewer` and outside-game
    /// sideboard entries (`LearnTakeLesson`, which stay in
    /// `Game::action_aliases` for lowering) are not emitted.
    pub fn decision_offer_aliases(&self, viewer: PlayerId) -> Vec<Vec<SubjectRef>> {
        let Ok(visible) = self.view(viewer) else {
            return Vec::new();
        };
        self.offer_aliases(&visible)
    }

    pub(crate) fn offer_aliases(&self, visible: &View<'_>) -> Vec<Vec<SubjectRef>> {
        let Some(space) = self.action_space() else {
            return Vec::new();
        };
        if space.player != Some(visible.viewer) {
            return Vec::new();
        }
        let mut by_offer = vec![Vec::new(); space.actions.len()];
        let aliases = self.action_aliases();
        if aliases.is_empty() {
            return by_offer;
        }
        for &(offer_index, alias_object) in aliases {
            let Some(slot) = by_offer.get_mut(offer_index) else {
                continue;
            };
            if visible.reference(alias_object).object.is_none() {
                continue;
            }
            if self.state.live(alias_object).is_none() {
                continue;
            }
            if let Some(identity) = self.observed_identity(alias_object) {
                slot.push(SubjectRef::Object {
                    id: identity.reference.into(),
                });
            }
        }
        by_offer
    }

    /// Public event identities captured before a transition so a permanent's
    /// later departure cannot turn a committed damage target into a guess.
    /// `object:<slot>` names each battlefield and graveyard appearance by the
    /// storage slot a committed `CardMoved` event reports, so a land played or
    /// a card discarded is named as the public object it became. Both zones
    /// are public to every viewer.
    ///
    /// `stack_source:<stack id>` names an ability's source while that exact
    /// appearance is in a public zone or revealed in hand for miracle. A board can
    /// show it without joining a later appearance of the same card (CR 400.7).
    /// A spell source carries the spell's own object id, the id its stack entry
    /// shows, and the link ends when the spell resolves or is countered.
    pub fn presentation_subjects(&self) -> std::collections::BTreeMap<String, SubjectRef> {
        let mut subjects = std::collections::BTreeMap::new();
        for (index, _) in self.state.players.iter().enumerate() {
            subjects.insert(
                format!("player:{index}"),
                SubjectRef::Player {
                    id: crate::experience::PlayerId(index as u8),
                },
            );
        }
        for index in 0..self.state.permanents.len() {
            if let Some(event) =
                self.permanent_event_ref(crate::state::game_object::PermanentId(index))
            {
                subjects.insert(
                    format!("permanent:{index}"),
                    SubjectRef::Object { id: event.into() },
                );
            }
        }
        for (index, _) in self.state.players.iter().enumerate() {
            let player = PlayerId(index);
            for zone in [
                crate::state::zone::ZoneType::Battlefield,
                crate::state::zone::ZoneType::Graveyard,
            ] {
                for object in self.state.zones.zone_objects(zone, player).iter() {
                    if let Some(identity) = self.observed_identity(*object) {
                        if let Some(slot) = identity.visible_slot {
                            subjects.insert(
                                format!("object:{slot}"),
                                SubjectRef::Object {
                                    id: identity.reference.into(),
                                },
                            );
                        }
                    }
                }
            }
        }
        for stacked in self.state.stack_objects.iter() {
            if matches!(stacked, crate::state::stack_object::StackObject::Spell(_)) {
                continue;
            }
            let Some(source) = stacked.source_object() else {
                continue;
            };
            let public = self
                .state
                .zones
                .zone_of(source)
                .is_some_and(|zone| zone.is_public())
                || matches!(stacked, StackObject::TriggeredAbility(trigger) if self.miracle_source(trigger).is_some());
            let Some(identity) = public.then(|| self.observed_identity(source)).flatten() else {
                continue;
            };
            if identity.visible_slot.is_some() {
                subjects.insert(
                    format!("stack_source:{}", stacked.id().0),
                    SubjectRef::Object {
                        id: identity.reference.into(),
                    },
                );
            }
        }
        subjects
    }

    /// Only the decision owner receives announcement/private continuation
    /// details. Other viewers receive the public owner/kind and committed facts.
    pub fn decision_context(&self, viewer: PlayerId) -> Option<DecisionContextView> {
        self.try_decision_context(viewer)
            .expect("valid decision context")
    }

    pub(crate) fn try_decision_context(
        &self,
        viewer: PlayerId,
    ) -> Result<Option<DecisionContextView>, AgentError> {
        let visible = self.view(viewer)?;
        let (holder, _) = visible.try_decision_holder()?;
        let Some(mut view) = self.decision_context_from_holder(&visible, &holder)? else {
            return Ok(None);
        };
        view.recent_facts = self
            .state
            .events
            .iter()
            .skip(self.state.events.len().saturating_sub(64))
            .filter_map(|event| {
                use crate::flow::event::GameEvent;
                match event {
                    GameEvent::Voted { player, object } => Some(format!(
                        "Seat {} voted for {}.",
                        player.0 + 1,
                        self.observed_object_name(*object)
                    )),
                    GameEvent::PermanentSacrificed {
                        object_id: object,
                        controller,
                        ..
                    } => Some(format!(
                        "Seat {} sacrificed {}.",
                        controller.0 + 1,
                        self.observed_object_name(*object)
                    )),
                    GameEvent::SpellCast {
                        object_id: object, ..
                    } => Some(format!(
                        "{} was cast; its announced costs are committed.",
                        self.state.source_base(*object).1.name
                    )),
                    GameEvent::SpellResolved { object_id: object } => Some(format!(
                        "{} finished resolving.",
                        self.state.source_base(*object).1.name
                    )),
                    GameEvent::SpellCountered {
                        object_id: object, ..
                    } => Some(format!(
                        "{} was countered.",
                        self.state.source_base(*object).1.name
                    )),
                    GameEvent::AbilityCountered {
                        source_object: Some(source_object),
                        ..
                    } => Some(format!(
                        "An ability of {} was countered.",
                        self.observed_object_name(*source_object)
                    )),
                    _ => None,
                }
            })
            .collect();
        let excess = view.recent_facts.len().saturating_sub(12);
        view.recent_facts.drain(..excess);
        Ok(Some(view))
    }

    /// Project current facts without the presentation-only event suffix.
    /// Capture separately admits policy history.
    pub(crate) fn decision_context_from_holder<'a>(
        &'a self,
        visible: &View<'a>,
        holder: &DecisionHolder,
    ) -> Result<Option<DecisionContextView>, AgentError> {
        let Some(space) = self.action_space() else {
            return Ok(None);
        };
        if self.is_game_over() {
            return Ok(None);
        }
        let Some((player, actor)) = space
            .actions
            .first()
            .map(|action| action.player())
            .zip(space.player)
        else {
            return Ok(None);
        };
        let mut view = DecisionContextView {
            pending: Vec::new(),
            actor: actor.0 as u8,
            stage: "priority".into(),
            instruction: "Choose an explicit legal offer to commit one decision.".into(),
            source: RequiredNullable(None),
            targets: Vec::new(),
            reserved_sacrifice: RequiredNullable(None),
            mana_cost: RequiredNullable(None),
            mana_progress: None,
            life_cost: None,
            chosen_mode: RequiredNullable(None),
            recent_facts: Vec::new(),
            announcing: None,
            paid: Vec::new(),
            copy_order: Vec::new(),
            retarget: None,
        };
        if let Some(opening) = self.state.opening() {
            let (stage, instruction) = opening.instruction();
            view.stage = stage.into();
            view.instruction = if visible.viewer == actor {
                instruction.into()
            } else {
                format!("Waiting for Seat {}.", actor.0 + 1)
            };
            return Ok(Some(view));
        }
        if actor != visible.viewer {
            view.stage = format!("{:?}", space.kind).to_lowercase();
            view.instruction = format!(
                "Waiting for Seat {}. Private continuation details are available only to that player.",
                actor.0 + 1
            );
            return Ok(Some(view));
        }
        let miracle = self.pending_miracle_cost();
        view.pending = self.pending_lines(visible)?;
        // A mana ability being paid for names itself and its own cost (CR
        // 605.3a); the spell or ability it pays toward waits underneath.
        let mana_activation = holder
            .suspended
            .iter()
            .rev()
            .find(|suspended| suspended.kind == DecisionKind::ManaUpfront);
        // CR 702.94a: a miracle reveal happens as its card is drawn, inside
        // whatever is drawing it, so the drawn card is the innermost frame.
        let program = if mana_activation.is_some() {
            None
        } else {
            miracle
                .and_then(|_| {
                    holder
                        .programs
                        .iter()
                        .rfind(|p| p.holder == ProgramHolder::Resolution)
                })
                .or_else(|| {
                    [
                        ProgramHolder::PlacingTrigger,
                        ProgramHolder::Announcement,
                        ProgramHolder::Resolution,
                    ]
                    .into_iter()
                    .find_map(|kind| holder.programs.iter().find(|p| p.holder == kind))
                })
        };
        let live = |reference: VisibleReference| {
            let display_id = reference.object? as u32;
            self.state.latest_objects().find_map(|(object, _)| {
                self.decision_object(object)
                    .filter(|view| view.display_id == display_id)
                    .map(|view| (object, view))
            })
        };
        let object = |reference: VisibleReference| {
            if let Some(player) = reference.player {
                return Some(self.decision_player(PlayerId(player)));
            }
            let id = reference.object? as u32;
            self.state
                .stack_objects
                .iter()
                .find(|entry| entry.id().0 == id)
                .map(|entry| self.decision_stack_entry(entry))
                .or_else(|| live(reference).map(|(_, view)| view))
        };
        let source = mana_activation
            .map(|activation| activation.source)
            .or_else(|| program.map(|program| program.source));
        if let Some(reference) = source {
            let profile = program.map_or(0, |program| program.spell_profile);
            view.source = RequiredNullable(
                live(reference)
                    .map(|(source, mut view)| {
                        // An announced inset spell is named for itself, not its
                        // card: on the stack it already shows that face (CR
                        // 601.2a); a card still being offered names it by profile.
                        let shown = if self.spell_on_stack(source).is_some() {
                            self.state[source].front_or_inset(SpellProfile::Front)
                        } else {
                            self.state[source]
                                .spell_profiles()
                                .find(|candidate| {
                                    !candidate.is_front()
                                        && spell_profile_code(*candidate) == profile
                                })
                                .and_then(|profile| {
                                    crate::cards::content_pack::default_content_pack()
                                        .spell_definition(&self.state[source], profile)
                                })
                        };
                        if let Some(spell) = shown {
                            view.label = spell.name.to_string();
                        }
                        view
                    })
                    .or_else(|| object(reference)),
            );
        }
        view.chosen_mode = RequiredNullable(
            mana_activation
                .and_then(|activation| activation.count)
                .or_else(|| program.and_then(|p| p.picks_owed.or(p.mode)))
                .map(|mode| mode as u32),
        );
        if let Some(program) = program {
            view.targets = program
                .targets
                .iter()
                .filter_map(|target| {
                    object(target.reference).map(|object| DecisionTargetView {
                        object,
                        clause: target.clause as u32,
                    })
                })
                .collect();
            view.reserved_sacrifice = RequiredNullable(program.sacrifice.and_then(object));
            if program.holder == ProgramHolder::Announcement {
                // Several chosen modes have no single index to show.
                if program.chosen_modes.len() > 1 {
                    let effects = if program.ability.is_some() {
                        self.pending_choice
                            .as_ref()
                            .and_then(PendingChoice::activation_program)
                            .map(|body| body.selected(&program.chosen_modes).into_owned())
                    } else if let Some(PendingChoice::SpellMode {
                        object,
                        cast,
                        chosen_modes,
                        ..
                    }) = self.pending_choice.as_ref()
                    {
                        let face = cast.spell(&self.state[*object]);
                        Some(face.spell_effects.selected(chosen_modes).into_owned())
                    } else {
                        self.pending_spell_cast()
                            .map(|(object, _)| self.announced_spell(object))
                            .transpose()?
                            .map(|spell| spell.bound.displayed().into_owned())
                    };
                    if let Some(effects) = effects.filter(|e| !e.is_empty()) {
                        view.pending
                            .push(format!("Chosen modes: {}", effects_description(&effects)));
                    }
                }
                if let Some(PendingChoice::SpellMode {
                    object,
                    cast,
                    chosen_modes,
                    ..
                }) = self.pending_choice.as_ref()
                {
                    let face = cast.spell(&self.state[*object]);
                    if let Some(left) = face
                        .spell_modes()
                        .and_then(|rule| rule.remaining_pawprints(chosen_modes))
                    {
                        view.pending.push(format!("{left} {{P}} remaining"));
                    }
                }
                if view.source.0.is_some() {
                    view.announcing = Some(
                        if program.ability.is_some() {
                            "activated_ability"
                        } else {
                            "spell"
                        }
                        .into(),
                    );
                }
            }
        }
        // A nested fee or spend has its own cost and payer.
        let announced = program.and_then(|program| program.mana.as_ref());
        let payment = holder
            .payment()
            .and_then(|owed| Some((owed.player, owed.cost.as_ref()?)))
            .or_else(|| announced.and_then(|mana| Some((mana.payer?, &mana.cost))));
        if let Some((payer, cost)) = payment {
            let remaining = self.unfunded_mana(payer, cost);
            let pool = self.state.players[payer.0].mana_pool.mana();
            let mut floating = [0_u32; 7];
            for amounts in
                std::iter::once(&pool.mana).chain(pool.classes().iter().map(|(_, amounts)| amounts))
            {
                for (total, &count) in floating.iter_mut().zip(amounts) {
                    *total += u32::from(count);
                }
            }
            view.mana_progress = Some(ManaProgressView {
                remaining: cost_symbols(&remaining),
                floating: mana_symbols(floating, &[], [0; 5], 0, 0),
            });
        }
        view.mana_cost = RequiredNullable(
            payment
                .map(|(_, cost)| cost)
                .or_else(|| announced.map(|mana| &mana.cost))
                .map(cost_symbols),
        );
        // Chosen objects and actually spent mana, in receipt order. Floating
        // mana is not part of this receipt.
        view.paid = self
            .pending_receipt()
            .iter()
            .flat_map(|(receipt, pending)| receipt.in_order().map(move |paid| (paid, *pending)))
            .map(|(paid, pending)| match paid {
                PaidWith::Object(paid) => PaidView {
                    phrase: contribution_phrase(visible, paid, pending),
                    object: if paid.how == crate::state::payment::How::Discarded {
                        self.state
                            .paid_discard(paid.object)
                            .and_then(|id| self.paid_object(id, visible))
                    } else {
                        self.paid_object(paid.object, visible)
                    },
                },
                PaidWith::Mana(unit) => PaidView {
                    phrase: spent_mana_phrase(visible, unit),
                    object: unit
                        .source
                        .and_then(|origin| self.paid_object(origin.object, visible)),
                },
            })
            .collect();
        if let Some((_, _, CostComponent::TapPower { selected, .. })) =
            self.paying().filter(|_| mana_activation.is_none())
        {
            view.paid.extend(selected.iter().filter_map(|&selected| {
                let object = self.paid_object(selected, visible)?;
                let duplicate = [PlayerId(0), PlayerId(1)]
                    .into_iter()
                    .flat_map(|player| self.iter_battlefield_permanents(player))
                    .filter_map(|permanent| self.permanent_object(permanent))
                    .any(|other| {
                        other != selected && self.observed_object_name(other) == object.label
                    });
                let label = if duplicate {
                    format!("{} · #{}", object.label, object.display_id)
                } else {
                    object.label.clone()
                };
                Some(PaidView {
                    phrase: format!("{label} will tap when you finish"),
                    object: Some(object),
                })
            }));
        }
        // The optional cost choice is named for what the card
        // offers: `CastCostChoice` asks bargain and alternative costs too.
        let cast_option = if let Some(PendingChoice::CastCostChoice {
            player,
            object,
            cast,
            step,
        }) = &self.pending_choice
        {
            let prompt = self.cast_cost_prompt(*player, *object, cast, *step);
            let spell = cast.spell(&self.state[*object]);
            if let Some(CastCostPrompt::Additional(_, _, cost)) = &prompt {
                if let Some(text) = conditional_spell_modes(spell, cost) {
                    view.pending.push(text);
                }
            }
            match prompt.as_ref() {
                Some(CastCostPrompt::Alternative(_, cost @ AlternativeCost::Pay { .. })) if cost.exile_from_hand_mana_value_x().is_some() => {
                    "Choose whether to exile a card from hand rather than pay the mana cost; X is its mana value.".to_string()
                }
                Some(CastCostPrompt::Alternative(_, cost @ AlternativeCost::Pay { .. })) if cost.exile_from_hand().is_some() => {
                    let cards = match cost.exile_from_hand_count() {
                        1 => "a card".to_string(),
                        2 => "two cards".to_string(),
                        n => format!("{n} cards"),
                    };
                    match cost.life() {
                        0 => format!("Choose whether to exile {cards} from hand rather than pay the mana cost: paying the cost uses the alternative."),
                        life => format!("Choose whether to pay {life} life and exile {cards} from hand rather than pay the mana cost."),
                    }
                }
                Some(CastCostPrompt::Alternative(_, route @ AlternativeCost::Pay { cost, .. })) => match cost.as_ref() {
                    crate::state::ability::PaymentCost::OpponentGainsLife(life) => format!("Choose whether to have an opponent gain {life} life instead of paying the mana cost."),
                    _ => format!("Choose whether to pay {} rather than the mana cost.", cost_description(&route.mana())),
                },
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Surge(cost))) => format!("Choose whether to pay the surge cost {}.", cost_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::WebSlinging(cost))) => format!("Choose whether to web-sling: pay {} and return a tapped creature you control to its owner's hand rather than pay the mana cost.", cost_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Evoke(crate::state::ability::PaymentCost::Mana(cost)))) => format!("Choose whether to evoke: pay {} rather than the mana cost; the permanent is sacrificed when it enters.", cost_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Evoke(cost))) => format!("Choose whether to evoke. Evoke cost: {}. If evoked, the permanent is sacrificed when it enters.", payment_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Emerge { cost, from })) => format!("Choose whether to emerge: pay {} and sacrifice {} rather than pay the mana cost; its mana value reduces the generic cost.", cost_description(cost), crate::agent::ability_description::with_indefinite_article(
                    &crate::agent::ability_description::predicate_description(from, "permanent"),
                )),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Blitz(cost))) => format!("Choose whether to blitz. Blitz cost: {}. If blitzed, the creature has haste and \"When this creature dies, draw a card,\" and is sacrificed at the beginning of the next end step.", payment_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Dash(cost))) => format!("Choose whether to dash: pay {} rather than the mana cost; the creature has haste and returns to its owner's hand at the next end step.", cost_description(cost)),
                Some(CastCostPrompt::Alternative(_, AlternativeCost::Sneak(cost))) => format!("Choose whether to cast with sneak, paying {} and returning an unblocked attacker you control to its owner's hand.", cost_description(cost)),
                Some(CastCostPrompt::Alternative(_,
                    AlternativeCost::Cleave(_) | AlternativeCost::Overload(_) | AlternativeCost::Bestow(_) | AlternativeCost::Impending(_),
                ))
                | None => String::new(),
                Some(CastCostPrompt::Casualty(_, instance)) => format!("Choose whether to pay casualty {} from {} #{}: sacrifice a creature with power {} or greater to copy this spell.", instance.power, self.observed_object_name(instance.grant.source), self.observed_object_id(instance.grant.source).0, instance.power),
                Some(CastCostPrompt::Conspire(_, grant)) => format!("Choose whether to conspire with {} #{} by tapping two untapped creatures you control that share a color with this spell. The copy triggers if the grant still applies when cast.", self.observed_object_name(grant.source), self.observed_object_id(grant.source).0),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::FlashSurcharge(cost))) => format!("Choose whether to {} to cast as though it had flash.", flash_surcharge_description(cost)),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Bargain)) => "Choose whether to bargain: sacrifice an artifact, enchantment or token as you cast this spell.".into(),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::CollectEvidence(value))) => format!("Choose whether to collect evidence {value}: exile cards with total mana value {value} or greater from your graveyard as you cast this spell."),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Gift(gift))) => format!("Choose whether to promise an opponent a gift ({}) as you cast this spell. An instant or sorcery gives it before its other effects; a permanent gives it when it enters.", gift.name()),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Optional(crate::state::ability::PaymentCost::TapPower { power, toward: Toward::Teamwork }))) => format!("Choose whether to cast using teamwork: tap any number of untapped creatures you control with total power {power} or more."),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Optional(crate::state::ability::PaymentCost::BeholdChosenType { count, .. }))) => format!("Choose whether to choose a creature type and behold {count} creatures of that type as you cast this spell."),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Buyback(cost))) => format!("Pay the buyback cost {} to return this spell to its owner's hand as it resolves?", payment_description(cost)),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Offspring(cost))) => format!("Choose whether to pay the offspring cost {}: if you do, a 1/1 token copy of this creature is created when it enters.", payment_description(cost)),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Casualty { cost, .. })) => format!("Choose whether to pay casualty ({}): if you do, copy this spell as you cast it.", payment_description(cost)),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Entwine(_))) => "Choose whether to entwine: pay the entwine cost to choose every mode of this spell.".into(),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Kicker(cost)))
                    if spell.additional_costs.iter()
                        .filter(|cost| matches!(cost, AdditionalCost::Kicker(_)))
                        .nth(1).is_some() =>
                {
                    format!("Choose whether to pay the kicker cost {}.", payment_description(cost))
                }
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Kicker(_))) => "Choose whether to pay the kicker cost.".into(),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Optional(_))) => "Choose whether to pay the optional additional cost as you cast this spell.".into(),
                Some(CastCostPrompt::Additional(_, _, AdditionalCost::Pay(_) | AdditionalCost::AnyNumber(_) | AdditionalCost::Multikicker(_) | AdditionalCost::Squad(_) | AdditionalCost::Replicate(_))) => String::new(),
            }
        } else {
            String::new()
        };
        let help_instruction;
        let discard_instruction;
        let reservation_instruction;
        let (stage, instruction) = match &self.pending_choice {
            Some(PendingChoice::Pay { player, payment }) => match &payment.owed[0] {
                CostComponent::Mana { .. } if !self.payment_help(*player, payment).is_empty() => {
                    let timing = if self.payment_help(*player, payment).delve.is_some() {
                        "Taps commit immediately. Cards chosen for delve are exiled together when payment completes."
                    } else {
                        "Each such payment commits immediately."
                    };
                    help_instruction = format!("Produce mana, pay part of the cost another way, or finish the announced payment. Produced mana stays in the pool until spending. Unusable and surplus mana remain floating. A chosen sacrifice leaves when the payment completes; activated mana abilities commit their own costs immediately. A creature tapped for convoke pays {{1}} or one mana of its color; an artifact tapped for improvise, a creature or artifact tapped for waterbend, or a graveyard card exiled for delve pays {{1}}. {} The payment ends once no mana is owed.", timing);
                    ("payment", help_instruction.as_str())
                }
                CostComponent::Mana { .. } => (
                    "payment",
                    "Produce mana or finish the announced payment. Produced mana stays in the pool until spending. Unusable and surplus mana remain floating. A chosen sacrifice leaves when the payment completes; activated mana abilities commit their own costs immediately. The payment ends once no mana is owed.",
                ),
                CostComponent::Behold { exile: false, .. } => (
                    "additional_cost",
                    "Choose a permanent you control or reveal an eligible card from your hand.",
                ),
                CostComponent::Behold { exile: true, .. } => (
                    "additional_cost",
                    "Choose a permanent you control or an eligible card in your hand to exile as a cost.",
                ),
                CostComponent::DiscardAtRandom => (
                    "additional_cost",
                    "Pay to discard a card chosen at random.",
                ),
                CostComponent::RevealChosen => ("additional_cost", "Reveal the creature type you chose."),
                CostComponent::DiscardHand => ("additional_cost", "Pay to discard your hand."),
                CostComponent::Choose(_) => (
                    "additional_cost",
                    "Choose an object this cost names. Nothing happens to it.",
                ),
                CostComponent::Unattach(_) => (
                    "additional_cost",
                    "Choose a permanent attached to this to unattach as a cost.",
                ),
                CostComponent::Blight(count) => (
                    "additional_cost",
                    if *count == 1 {
                        "Choose a creature you control to put a -1/-1 counter on as a cost."
                    } else {
                        "Choose a creature you control to put all the -1/-1 counters on as a cost."
                    },
                ),
                CostComponent::Exile { .. } => {
                    ("additional_cost", "Choose a card to exile as a cost.")
                }
                CostComponent::BeholdChosenType { .. } => (
                    "additional_cost",
                    "Choose a creature type to behold. Many types are offered in groups first.",
                ),
                CostComponent::AnyOf(_) => ("additional_cost", "Choose how to pay the cost."),
                CostComponent::ExileFromHand { predicate, remaining, toward: Toward::Printed } => {
                    let card = predicate_description(predicate, "card");
                    reservation_instruction = format!("Choose a {card} to exile from your hand. {remaining} remaining.");
                    ("additional_cost", reservation_instruction.as_str())
                }
                CostComponent::ExileFromHand { .. } => (
                    "additional_cost",
                    "Choose a card in hand to exile to pay this cost.",
                ),
                CostComponent::Discard if payment.operation.spell().is_some() => (
                    "additional_cost",
                    "Choose another card in hand to discard as an additional cost to cast this spell.",
                ),
                CostComponent::Discard => (
                    "additional_cost",
                    "Choose a card to discard as an activation cost.",
                ),
                CostComponent::DiscardMatching(predicate) => {
                    discard_instruction = format!(
                        "Choose a {} to discard as an activation cost.",
                        predicate_description(predicate, "card"),
                    );
                    ("additional_cost", discard_instruction.as_str())
                }
                CostComponent::Tap(_, Toward::Station) => (
                    "additional_cost",
                    "Choose another untapped creature to tap to station. The ability puts charge counters equal to that creature's power on its source as it resolves.",
                ),
                CostComponent::Tap(..) => (
                    "additional_cost",
                    "Choose an untapped permanent to tap as an activation cost.",
                ),
                CostComponent::Sacrifice(..) | CostComponent::ReturnToHand(..) => {
                    let verb = if matches!(payment.owed[0], CostComponent::Sacrifice(..)) {
                        "sacrifice"
                    } else {
                        "return to its owner's hand"
                    };
                    let balance = payment
                        .reserved_remaining()
                        .map_or_else(String::new, |(_, count)| {
                            format!(" {count} still owed, including this one.")
                        });
                    reservation_instruction = format!(
                        "Choose a permanent to {verb}.{balance} Each selection is reserved until the announced payment completes."
                    );
                    ("additional_cost", reservation_instruction.as_str())
                }
                CostComponent::Reveal(_) => (
                    "additional_cost",
                    "Choose a matching card from your hand to reveal.",
                ),
                CostComponent::Forage { .. } => (
                    "additional_cost",
                    "To forage, sacrifice a Food, which is reserved until the announced payment completes, or exile three cards from your graveyard one at a time; the first card chosen commits to exiling three. Chosen cards are reserved and exiled together as the payment completes.",
                ),
                CostComponent::ExileFromGraveyard { .. } => (
                    "additional_cost",
                    "Choose a card in your graveyard to exile as an activation cost. Chosen cards are reserved and exiled together, in one event, as the payment completes.",
                ),
                CostComponent::ExileFromGraveyardSymbols { .. } => (
                    "additional_cost",
                    "Choose cards in your graveyard to exile as a cost, one at a time. Once the chosen cards hold the required mana symbols you may finish paying or choose more. Chosen cards are reserved and exiled together, in one event, as the payment completes.",
                ),
                CostComponent::CollectEvidence { .. } => (
                    "additional_cost",
                    "Choose cards from your graveyard one at a time. Once their total mana value reaches the required amount, finish or choose more. The chosen cards are exiled together when payment completes.",
                ),
                CostComponent::ExileFromGraveyardCardTypes { .. } => (
                    "additional_cost",
                    "Choose cards in your graveyard to exile as a cost, one at a time. Once the chosen cards hold the required number of card types you may finish paying or choose more. Chosen cards are reserved and exiled together, in one event, as the payment completes.",
                ),
                CostComponent::Craft { slots, .. } if !slots.is_empty() => (
                    "additional_cost",
                    "Choose permanents you control or cards in your graveyard to exile as craft materials, one at a time, each filling a different material. Chosen cards are reserved and exiled together as the payment completes.",
                ),
                CostComponent::Craft { .. } => (
                    "additional_cost",
                    "Choose permanents you control or cards in your graveyard to exile as craft materials, one at a time. Once you have chosen the required number you may finish paying or choose more. Chosen cards are reserved and exiled together as the payment completes.",
                ),
                CostComponent::RemoveCounters {
                    choosing_from: None,
                    ..
                } => (
                    "additional_cost",
                    "Choose a permanent with a counter that can pay this cost. Chosen counters are reserved and removed together when the payment completes.",
                ),
                CostComponent::RemoveCounters { .. } => (
                    "additional_cost",
                    "Choose which kind of counter to remove from the chosen permanent. Each mode is one counter kind on it.",
                ),
                CostComponent::TapPays { .. } => (
                    "payment",
                    "Choose what the permanent just tapped pays: an owed color or {1} by convoke, {1} by improvise, or {1} of the waterbend cost. Each mode names the same payment in every decision; only payable ones are offered.",
                ),
                CostComponent::Life(_)
                | CostComponent::LifeForMana(_)
                | CostComponent::OpponentGainsLife(_)
                | CostComponent::RemoveSourceCounters(..)
                | CostComponent::AddCounters(..)
                | CostComponent::RemovePlayerCounters(..)
                | CostComponent::GetCounters(..)
                | CostComponent::Loyalty(_)
                | CostComponent::Source(_)
                | CostComponent::Grantor(..) => {
                    unreachable!("paid as the payment completes, after its mana")
                }
                CostComponent::ExileTotalManaValue { .. } => (
                    "additional_cost",
                    "Choose one or more permanents with total mana value X. They go into exile together when payment completes.",
                ),
                CostComponent::SacrificePower { .. } => (
                    "additional_cost",
                    "Choose creatures to sacrifice. When their total power is enough, you can finish or choose more. They are sacrificed together when you finish.",
                ),
                CostComponent::TapPower {
                    toward: Toward::Saddle,
                    ..
                } => (
                    "additional_cost",
                    "Choose creatures to saddle. When their total power is enough, you can finish or choose more. They tap together when you finish.",
                ),
                CostComponent::TapPower {
                    toward: Toward::Teamwork,
                    ..
                } => (
                    "additional_cost",
                    "Choose creatures to tap for teamwork. When their total power is enough, you can finish or choose more. They tap together when you finish.",
                ),
                CostComponent::TapPower { .. } => (
                    "additional_cost",
                    "Choose creatures to crew. When their total power is enough, you can finish or choose more. They tap together when you finish.",
                ),
            },
            Some(PendingChoice::ChooseTargets { .. } | PendingChoice::ActivatedTarget(_)) => (
                "targets",
                "Choose a target for the current clause. Previously selected targets remain bound to their clauses.",
            ),
            Some(PendingChoice::DivideAmount { .. }) => (
                "divide",
                "Assign this target's share; each target receives at least 1, and the last target receives the remainder.",
            ),
            Some(
                PendingChoice::AnnounceHybrid { .. } | PendingChoice::ActivationHybrid { .. },
            ) => ("mode", "Choose how to pay the hybrid mana symbol."),
            Some(PendingChoice::ActivationMode(_)) => ("mode", "Choose an ability mode."),
            Some(PendingChoice::SpellMode { .. }) => ("mode", "Choose a spell mode."),
            Some(PendingChoice::ActivationUnattach { .. }) => (
                "announcement",
                "Choose the Equipment to unattach as the cost. Its mana value is the amount to divide among the targets.",
            ),
            Some(PendingChoice::TurnFaceUpX { .. }) => (
                "announcement",
                "Choose the value of X for the turn-up cost. Each choice is a value you can pay.",
            ),
            Some(PendingChoice::ActivationX { .. }) => (
                "announcement",
                "Choose the value of X. Each choice is a value the announced total cost can pay.",
            ),
            Some(PendingChoice::FreeCastChoice { .. }) => (
                "additional_cost",
                "Choose whether to cast this spell without paying its mana cost. Decline to continue with the other available costs.",
            ),
            Some(PendingChoice::CastCostChoice { .. }) => ("additional_cost", cast_option.as_str()),
            Some(PendingChoice::AnnounceAdditionalCount { object, cast, slot, .. }) => ("additional_cost", match cast.spell(&self.state[*object]).additional_costs[*slot] {
                AdditionalCost::Multikicker(_) => "Choose how many times to kick this spell.",
                AdditionalCost::AnyNumber(crate::state::ability::PaymentCost::Sacrifice(_)) => "Choose how many permanents to sacrifice to reduce the cost.",
                AdditionalCost::AnyNumber(_) => "Choose how many cards to exile from your hand to reduce the cost.",
                AdditionalCost::Squad(_) => "Choose how many times to pay the squad cost.",
                _ => "Choose how many times to pay the additional cost.",
            }),
            Some(PendingChoice::AdditionalCost { .. }) => {
                ("additional_cost", "Choose how to pay the additional cost.")
            }
            Some(PendingChoice::EmergeSacrifice { .. }) => (
                "additional_cost",
                "Choose a permanent to sacrifice to emerge. The cost is reduced by generic mana equal to its mana value.",
            ),
            Some(PendingChoice::Splice { .. }) => (
                "additional_cost",
                "Choose the next card to splice in resolution order, or finish to reveal all chosen cards together.",
            ),
            Some(PendingChoice::HarmonizeTap { .. }) => (
                "additional_cost",
                "Choose a creature to tap for harmonize, or decline. The cost is reduced by generic mana equal to its power.",
            ),
            Some(PendingChoice::AnnounceX {
                object: object_id,
                cast,
                ..
            }) if cast.spell(&self.state[*object_id]).replicate().is_some() => (
                "mode",
                "Announce how many times to pay the replicate cost; each offer's mode index is that count, and the spell is copied once per payment.",
            ),
            Some(PendingChoice::AnnounceX { .. }) => (
                "mode",
                "Announce the value of X; each offer's mode index is that value.",
            ),
            None => match space.kind {
                crate::agent::action::ActionSpaceKind::DeclareAttacker => (
                    "declare_attackers",
                    "Choose each attack declaration, including the legal nonparticipation offers. Submitted declarations are committed.",
                ),
                crate::agent::action::ActionSpaceKind::DeclareBlocker => (
                    "declare_blockers",
                    "Choose each block declaration, including the legal nonparticipation offers. Submitted declarations are committed.",
                ),
                _ => (
                    "priority",
                    "Choose an explicit legal offer to commit one decision.",
                ),
            },
        };
        view.stage = stage.into();
        view.instruction = instruction.into();
        if let Some(suspended) = &self.state.suspended_decision {
            let name_instruction;
            let (stage, instruction) = match &suspended.decision {
                Decision::EnterAttacking { .. } => (
                    "resolution_choice",
                    "Choose who or what the entering creature attacks.",
                ),
                Decision::OrderEntryChoices { .. } => (
                    "order_entry_choices",
                    "Choose the entering permanent whose choice you want to make next.",
                ),
                Decision::Behold(_) => (
                    "behold",
                    "Choose a permanent you control or reveal an eligible card from your hand. Decline when offered.",
                ),
                Decision::Proliferate { .. } => (
                    "proliferate",
                    "Choose permanents or players with counters, then finish to add one of each kind they already have.",
                ),
                Decision::ChooseEntryValue { question, .. } if question.object.is_none() => {
                    ("resolution_choice", "Choose a value for this effect.")
                }
                Decision::ChooseEntryValue { .. } => {
                    ("entry_choice", "Choose for the entering permanent.")
                }
                Decision::AttachOnEntry { aura, .. } if self.state.entry_object(*aura).has_subtype("Aura") => (
                    "attach_on_entry",
                    "Choose what the Aura enters attached to.",
                ),
                Decision::AttachOnEntry { .. } => (
                    "attach_on_entry",
                    "Choose what the Equipment enters attached to.",
                ),
                Decision::Vote { .. } => (
                    "vote",
                    "Vote publicly for one permanent. All permanents tied for the most votes are selected.",
                ),
                Decision::EachPlayerMay { .. } => (
                    "each_player_may",
                    "Choose whether to take the optional effect.",
                ),
                Decision::EnterAsCopy { .. } => (
                    "resolution_choice",
                    "Choose a permanent or graveyard card to copy, or decline this copy replacement.",
                ),
                Decision::ManaUpfront {activation,..} if activation.needs_x() => ("announcement","Choose the value of X for this mana ability before paying its costs."),
                Decision::ManaUpfront {
                    departure_remaining,
                    tap_remaining: 0,
                    activation,
                    ..
                } if *departure_remaining > 0 && activation.exile.is_some() => (
                    "exile_payment",
                    "Choose a permanent to exile to pay the mana ability's cost.",
                ),
                Decision::ManaUpfront {
                    departure_remaining,
                    tap_remaining: 0,
                    ..
                } if *departure_remaining > 0 => (
                    "additional_cost",
                    "Choose a permanent to sacrifice to pay the mana ability's cost. Each selection is reserved and sacrificed with the other costs; the continuation records the unpaid count.",
                ),
                Decision::ManaUpfront { tap_remaining, .. } if *tap_remaining > 0 => (
                    "tap_payment",
                    "Choose an untapped permanent to pay the ability's tap cost. Each selected tap is reserved until the mana ability pays its costs.",
                ),
                decision if decision.mana_forage_exiled() == Some(0) => (
                    "additional_cost",
                    "Forage to pay for this mana ability. Sacrifice a Food or exile three cards from your graveyard.",
                ),
                decision if decision.mana_forage_exiled().is_some() => (
                    "additional_cost",
                    "Choose another graveyard card. All three cards go to exile together.",
                ),
                decision if decision.mana_evidence_threshold().is_some() => (
                    "additional_cost",
                    "Choose cards to exile from your graveyard to collect evidence for this mana ability.",
                ),
                Decision::ManaUpfront { .. } => (
                    "mana_payment",
                    "Pay the mana ability activation cost before choosing its output.",
                ),
                Decision::ManaChoice {
                    production: crate::flow::decision::ManaProduction::Bonus { .. },
                    ..
                } => (
                    "mana_color",
                    "Choose the type of mana the source's triggered mana ability adds, one of the types the tapped permanent's mana ability produced. The tapping player chooses; the produced mana is already in the pool and this does not open priority.",
                ),
                Decision::ManaSpend { .. } => (
                    "mana_spend",
                    "Choose one unit of mana to spend. Its color, restriction, spend effect and expiry are retained. Each offered choice can complete every saved payment; spent units cannot be undone.",
                ),
                Decision::ManaChoice { .. } => (
                    "mana_color",
                    "Choose the mana to add. The mana ability's activation costs have already committed; this does not open priority.",
                ),
                Decision::ChooseObject { .. } => (
                    "resolution_choice",
                    "Choose an eligible permanent for the resolving instruction (sacrifice, tap, ...), not as an announcement cost.",
                ),
                Decision::Learn { .. } => (
                    "learn",
                    "Take a Lesson, discard and draw, or decline Learn. Navigation does not commit a choice.",
                ),
                Decision::Scry { .. } => ("scry", "Choose the placement of the inspected cards."),
                Decision::OrderLibrary { end, .. } => match OrderedEnd::from(*end) {
                    OrderedEnd::Bottom => (
                        "order_library_bottom",
                        "Choose which remaining card to draw first among these cards. The whole order goes on the bottom after the final choice.",
                    ),
                    OrderedEnd::Top => (
                        "order_library_top",
                        "Choose which remaining card to draw next. Earlier choices stay above later choices; the last card is placed automatically.",
                    ),
                },
                Decision::ChooseRoomDoor { .. } => (
                    "choose_room_door",
                    "Choose which door of the Room to lock or unlock.",
                ),
                Decision::OrderGraveyard {..} => ("order_graveyard","Order the cards in your graveyard, top card first."),
                Decision::OrderSpellCopies {
                    recipients, next, ..
                } => {
                    view.copy_order = recipients[..*next]
                        .iter()
                        .filter_map(|&recipient| {
                            visible.reference(recipient).object?;
                            self.decision_object(recipient)
                        })
                        .collect();
                    (
                        "order_spell_copies",
                        "Choose which remaining target's copy should resolve next. All copies go on the stack when the order is complete.",
                    )
                }
                Decision::ManifestDread { .. } => (
                    "manifest_dread",
                    "Choose a card to manifest. Put the other into your graveyard.",
                ),
                Decision::Surveil { .. } => (
                    "surveil",
                    "Choose inspected cards to put into your graveyard, then keep and order the rest on top.",
                ),
                Decision::ChooseConniver { .. } => (
                    "choose_conniver",
                    "Choose which of your permanents connives next.",
                ),
                Decision::OrderMeldedCards { .. } => (
                    "order_melded_cards",
                    "Choose the relative order of the two cards leaving the battlefield.",
                ),
                Decision::AssignCombatDamage {
                    blocker: None, ..
                } => (
                    "assign_combat_damage",
                    "Choose whether the attacker assigns all its combat damage to the defender as though it weren't blocked, or among its blockers.",
                ),
                Decision::AssignCombatDamage { .. } => (
                    "assign_combat_damage",
                    "Assign combat damage from the attacker.",
                ),
                Decision::OrderReplacement { .. }
                    if space.actions.iter().any(|action| {
                        matches!(action, crate::agent::action::Action::Decline { .. })
                    }) =>
                {
                    (
                        "order_replacement",
                        "Choose the next replacement to apply to the proposed event, or decline the optional one.",
                    )
                }
                Decision::AllocateRedirection(_) => (
                    "allocate_redirection",
                    "Choose how much of the redirected damage to move away from this recipient.",
                ),
                Decision::OrderReplacement { .. } => (
                    "order_replacement",
                    "Choose the next replacement to apply to the proposed event.",
                ),
                Decision::ChoosePaymentX {
                    kind: PaymentXKind::Repeat(_),
                    ..
                } => (
                    "resolution_payment",
                    "Choose how many times to pay the displayed cost, or decline.",
                ),
                Decision::ChoosePaymentX {
                    kind: PaymentXKind::CollectEvidence,
                    ..
                } => (
                    "resolution_payment",
                    "Choose X, the mana value to exile from your graveyard as evidence, or decline.",
                ),
                Decision::ChoosePaymentX { .. } => (
                    "resolution_payment",
                    "Choose X for the optional payment, or decline. Targets are chosen only after payment.",
                ),
                Decision::SearchNamed { name: None, .. } => (
                    "private_search",
                    "Inspect the searched zones, then stop and shuffle. There is no chosen name to match.",
                ),
                Decision::SearchNamed {
                    owner,
                    name,
                    remaining,
                    any_number,
                    ..
                } if !self.can_stop_named_search(
                    *owner,
                    name.as_deref(),
                    *remaining,
                    *any_number,
                ) =>
                {
                    (
                        "private_search",
                        "Choose a matching card to exile. You must exile all graveyard matches before you can stop and shuffle.",
                    )
                }
                Decision::SearchNamed { .. } => (
                    "private_search",
                    "Inspect the searched zones. Choose a matching card to exile, or stop and shuffle.",
                ),
                Decision::Payment(progress)
                    if matches!(progress.owed.first(), Some(CostComponent::Discard)) =>
                {
                    (
                        "resolution_payment",
                        "Choose a card from your hand to discard, or decline.",
                    )
                }
                Decision::Payment(progress)
                    if matches!(progress.owed.first(), Some(CostComponent::GetCounters(..))) =>
                {
                    (
                        "resolution_payment",
                        "Get the stated counters for the resolving effect, or decline. The counters are put on you at once.",
                    )
                }
                Decision::Payment(progress)
                    if matches!(progress.owed.first(), Some(CostComponent::RemovePlayerCounters(..))) =>
                {
                    (
                        "resolution_payment",
                        "Pay the stated counters from your own supply, or decline when offered.",
                    )
                }
                Decision::Payment(progress)
                    if matches!(progress.owed.first(), Some(CostComponent::CollectEvidence { .. })) =>
                {
                    (
                        "resolution_payment",
                        "Choose cards from your graveyard one at a time; once their total mana value reaches the required amount, finish or choose more. Chosen cards are reserved and exiled together when payment completes, or decline when offered.",
                    )
                }
                Decision::Payment(_) => (
                    "resolution_payment",
                    "Choose a legal payment for the resolving effect, or decline when offered. Submitted costs remain committed.",
                ),
                Decision::NameCard { scope, .. } if !scope.filter.is_any() => {
                    let (article, noun) = scope.filter.qualifier().expect("a narrowed filter");
                    name_instruction = if scope.is_leaf() {
                        format!("Choose {article} {noun} card name.")
                    } else {
                        format!("Choose the group containing the {noun} card name you want. Choosing a group only narrows the prompt.")
                    };
                    ("name_card", name_instruction.as_str())
                }
                Decision::NameCard { scope, .. } if !scope.is_leaf() => (
                    "name_card",
                    "Choose the group of names containing the card name you want. Choosing a group names nothing and commits nothing; the next choice offers the group's names or smaller groups.",
                ),
                Decision::NameCard { .. } => (
                    "name_card",
                    "Choose a card name from this group of the installed naming vocabulary.",
                ),
                Decision::ChooseOption { options, .. } => match options.as_slice() {
                    [take, decline] if !take.is_empty() && decline.is_empty() => (
                        "optional_effect",
                        "Choose whether to take the optional effect.",
                    ),
                    _ => ("resolution_mode", "Choose a mode for the resolving effect."),
                },
                Decision::Discard { .. } => (
                    "discard",
                    "Choose a card to discard, or decline when offered.",
                ),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::OutsideGame,
                    look: Some(crate::flow::decision::LibraryLook::Revealed),
                    ..
                } => (
                    "sealed_pack",
                    "Choose a card from the opened booster pack to put into your hand.",
                ),
                Decision::SelectObjects { .. }
                    if suspended.decision.library_look()
                        == Some(crate::flow::decision::LibraryLook::Private) =>
                {
                    (
                        "private_inspection",
                        "Choose from the library cards you looked at, or decline. Only you have seen them; a later instruction says whether a chosen card is revealed.",
                    )
                }
                Decision::SelectObjects { .. }
                    if suspended.decision.library_look()
                        == Some(crate::flow::decision::LibraryLook::Revealed) =>
                {
                    (
                        "select_cards",
                        "Choose from the library cards revealed to every player, or decline when offered. The resolving effect says where the chosen cards and the rest go.",
                    )
                }
                Decision::SelectObjects { walk: Some(_), .. } => (
                    "each_player_chooses",
                    "Choose from the eligible objects for yourself. Each player chooses in turn, then the resolving effect acts on every player's choices together.",
                ),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::Library,
                    selected,
                    from,
                    ..
                } => (
                    "private_search",
                    if selected.is_empty() && from.as_ref().is_some_and(|d| d.whole_zones().len() > 1) {
                        "Choose an eligible card from the searched zones or find nothing when offered."
                    } else if selected.is_empty() {
                        "Choose an eligible card from the library or find nothing when offered."
                    } else {
                        "Choose another eligible card or finish searching when offered."
                    },
                ),
                Decision::SelectObjects {
                    origin:
                        crate::flow::decision::SelectionOrigin::AsEnters(
                            crate::state::payment::How::Sacrificed,
                        ),
                    ..
                } => (
                    "as_enters_sacrifice",
                    "Choose permanents to sacrifice as this enters, then finish selection.",
                ),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::AsEntersCounter,
                    ..
                } => (
                    "as_enters_counter",
                    "Choose a permanent to put a counter on as this enters.",
                ),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::AsEnters(_),
                    ..
                } => (
                    "as_enters_exile",
                    "Choose cards to exile as this enters, then finish selection.",
                ),
                Decision::SelectObjects {
                    origin: crate::flow::decision::SelectionOrigin::UntapLimit,
                    ..
                } => (
                    "untap_limit",
                    "Choose which permanents untap during your untap step, then finish selection.",
                ),
                Decision::SelectObjects { .. } => (
                    "select_cards",
                    "Choose from the eligible cards, then finish selection when offered.",
                ),
                Decision::LegendRule { .. } => {
                    ("legend_rule", "Choose which legendary permanent to keep.")
                }
                Decision::DiscardFromRevealedHand { optional: true, .. } => (
                    "revealed_hand",
                    "You may choose a card from the revealed hand for its owner to discard, or decline.",
                ),
                Decision::DiscardFromRevealedHand { .. } => (
                    "revealed_hand",
                    "Choose a card from the revealed hand for its owner to discard.",
                ),
                Decision::CastDuringResolution { offer, .. }
                    if offer.cost == PlayCost::WithoutPayingManaCost =>
                (
                    "free_cast",
                    "Choose a spell to cast without paying its mana cost, or decline.",
                ),
                Decision::CastDuringResolution { offer, .. } if matches!(offer.cost, PlayCost::PayCountersManaValue(_)) => (
                    "resolution_cast",
                    "Choose a spell and pay counters equal to its mana value plus any additional costs, or decline.",
                ),
                Decision::CastDuringResolution { offer, .. } if offer.cost == PlayCost::Discard => (
                    "resolution_cast",
                    "Choose a spell to cast now by discarding a card rather than paying its mana cost, or decline.",
                ),
                Decision::CastDuringResolution { .. } => (
                    "resolution_cast",
                    "Choose a spell to cast now, paying its costs, or decline.",
                ),
                Decision::DistributeCounters { .. } => (
                    "distribute_counters",
                    "Assign the next counter. All counters are placed together after the last choice.",
                ),
                Decision::Retarget { object, chosen, .. } => {
                    let keep = space.actions.iter().any(|action| {
                        matches!(action, crate::agent::action::Action::Decline { .. })
                    });
                    view.retarget = Some(RetargetView {
                        subject: self.retarget_subject(object, visible),
                        chosen: chosen
                            .iter()
                            .map(|target| self.decision_target(*target, visible))
                            .collect(),
                        keep: keep.then(|| KeepTargetView {
                            target: RequiredNullable(
                                self.inherited_target(object, chosen.len())
                                    .and_then(|target| self.decision_target(target, visible)),
                            ),
                        }),
                    });
                    let instruction = match object {
                        Retargeted::Copy(_) => {
                            "Choose new targets for the copy, or keep its targets when offered. The copy goes on the stack after you finish."
                        }
                        Retargeted::Stack(_) => {
                            "Choose a new target for the spell or ability on the stack, or keep its target when offered."
                        }
                    };
                    ("retarget", instruction)
                }
                Decision::ExileLinked { .. } => (
                    "linked_exile",
                    "Choose a card to exile; the resolving ability's controller may later cast it as that ability allows.",
                ),
                Decision::PartitionPiles {
                    outcome: crate::flow::decision::PileOutcome::SacrificeChosen,
                    ..
                } => (
                    "partition_piles",
                    "Put the indicated permanent into pile 1 or pile 2. The chosen player then sacrifices every permanent in the pile of their choice.",
                ),
                Decision::ChoosePile {
                    outcome: crate::flow::decision::PileOutcome::SacrificeChosen,
                    ..
                } => (
                    "choose_pile",
                    "Choose which pile to sacrifice. Every permanent in it is sacrificed; the other pile stays.",
                ),
                Decision::ChoosePile {
                    outcome: crate::flow::decision::PileOutcome::ExileTurnFaceUp,
                    ..
                } => (
                    "turn_pile_face_up",
                    "Choose which pile of face-down exiled cards to turn face up. The other pile stays face down.",
                ),
                Decision::ChoosePile {
                    outcome: crate::flow::decision::PileOutcome::ExileHandOrGraveyard,
                    ..
                } => (
                    "choose_pile",
                    "Choose which exiled pile its owner puts into their hand. The other pile goes to their graveyard.",
                ),
                Decision::PartitionPiles { public: true, .. } => (
                    "partition_piles",
                    "Put the indicated card into one of the two revealed piles. The pile chosen by the other player goes to the library owner's hand.",
                ),
                Decision::PartitionPiles { .. } => (
                    "partition_piles",
                    "Put the indicated card into the face-up or face-down pile. Your opponent sees the face-up cards once the piles are complete.",
                ),
                Decision::ChoosePile { .. } => (
                    "choose_pile",
                    "Choose which pile its owner puts into their hand. The other pile goes to their graveyard.",
                ),
                Decision::OpponentSplitsRevealed { .. } => (
                    "choose_revealed",
                    "Choose from the cards your opponent revealed; the resolving effect says where the chosen cards and the rest go.",
                ),
            };
            view.stage = stage.into();
            view.instruction = instruction.into();
            if let Decision::SelectObjects {
                walk: Some(walk),
                origin,
                ..
            } = &suspended.decision
            {
                if let Some(card_type) = walk.card_type {
                    let kind = crate::agent::ability_description::card_type(card_type);
                    view.instruction = format!("Choose a permanent of type {kind}.");
                }
                if let Some(subtype) = &walk.subtype {
                    view.instruction = format!("Choose a permanent of subtype {subtype}.");
                }
                // CR 101.4: choices from public zones are known to later choosers.
                if *origin != crate::flow::decision::SelectionOrigin::Hand
                    && !walk.chosen.is_empty()
                {
                    let names: Vec<String> = walk
                        .chosen
                        .iter()
                        .map(|&object| self.observed_object_name(object))
                        .collect();
                    view.instruction
                        .push_str(&format!(" Already chosen: {}.", names.join(", ")));
                }
            }
            // The reveal is not a payment: it has no cost to show, and the
            // card it names is the one just drawn.
            if let Some(cost) = miracle {
                let card = view
                    .source
                    .0
                    .as_ref()
                    .map_or("the drawn card", |source| &source.label);
                view.stage = "miracle".into();
                view.instruction = format!(
                    "Reveal {card} for miracle, or don't. If you reveal it, you may cast it for {} when the miracle ability resolves.",
                    cost_description(cost)
                );
                view.mana_cost = RequiredNullable(None);
                view.mana_progress = None;
            }
            // A payment asked outside any frame (a land's "pay 2 life" as it
            // enters) still names its price and the entering card.
            if let Decision::Payment(progress) = &suspended.decision {
                if let (None, Some(entry)) = (&view.source.0, progress.entry) {
                    view.source = RequiredNullable(self.decision_object(entry));
                }
                if let Some(crate::flow::payment::CostComponent::Life(amount)) =
                    progress.owed.first()
                {
                    let purpose = view
                        .source
                        .0
                        .as_ref()
                        .map_or("the resolving effect", |source| &source.label);
                    view.instruction = format!(
                        "Pay {amount} life for {purpose}, or decline. Paying is offered only when your life total is at least that amount, and the life is lost at once."
                    );
                    view.life_cost = Some(*amount);
                }
            }
        }
        if let Some(placement) = self
            .state
            .trigger_placement
            .as_ref()
            .filter(|_| self.pending_choice.is_none())
        {
            let choosing_mode = placement
                .placing
                .as_ref()
                .is_some_and(|trigger| self.pending_mode_rule(trigger).is_some());
            view.stage = if choosing_mode {
                "trigger_mode"
            } else if placement.placing.is_some() {
                "trigger_targets"
            } else {
                "order_triggers"
            }
            .into();
            view.instruction = if let Some(trigger) = &placement.placing {
                let mut descriptions =
                    crate::agent::ability_description::TriggerDescriptions::default();
                let Some(description) = descriptions.pending(visible, trigger) else {
                    return Ok(None);
                };
                if choosing_mode {
                    format!(
                        "{description}. Choose this ability's mode, then its targets, before placing the next one."
                    )
                } else {
                    format!(
                        "{description}. Choose targets for this ability before placing the next one. Earlier placements and paid costs remain committed."
                    )
                }
            } else {
                "Choose the next ability to put on the stack. Later placements resolve first. Each selection commits immediately.".into()
            };
        }
        if actor != player {
            view.instruction = format!(
                "Seat {} chooses for Seat {} using that player's resources. {}",
                actor.0 + 1,
                player.0 + 1,
                view.instruction
            );
        }
        Ok(Some(view))
    }
}
