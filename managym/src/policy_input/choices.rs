//! Resolve each published action against the decision that offered it.
use super::{
    answer, append_term, inset_word,
    instructions::effect_program,
    literal,
    nodes::EventWord,
    number, program,
    replacements::{bottom_of_library_instead_of_graveyard, exile_instead_of_graveyard, name_word},
    AnswerLabel, AskTerm, EdgeKind, EffectNode, Instructions, NodeData, PolicyInputError, Program,
    Projection, Relation, TextTerm, Word,
};
use crate::state::stack_object::TargetAnswers;
use crate::{
    agent::action::{Action, ActionSpaceKind},
    cards::{
        content_pack::default_content_pack,
        tokens::{public_activation, ProgramKind, TokenKind},
    },
    flow::{
        cast_permission::{PlayGrant, PlayRoute, FORETELL_ACTION_COST},
        combat::AttackTarget,
        decision::{
            payment_x_cost, pile_members, CastOffer, Decision, Leftover, ManaProduction,
            ManaUpfrontActivation, OfferedCards, PaymentXKind, PileOutcome, SelectionDomain,
            SelectionOrigin, SpendCompletion, SuspendedResolution,
        },
        game::{
            ActivatedTargeting, ActivationSource, CastChoiceStep, DivisionParent, PendingChoice,
            SpellTargeting,
        },
        opening::{OpeningChoice, Stage as OpeningStage},
        payment::{
            BeholdTypeOption, CostComponent, CostPip, LifePayment, Operation, Payment,
            PaymentProgress, TapPayment,
        },
        play::CastCostPrompt,
        retarget::Retargeted,
        trigger::{PendingTrigger, TriggerPlacement},
    },
    state::{
        ability::{
            Effect, LibraryEnd, ObjectSelector, PaymentCost, Program as AbilityProgram, TriggerRule,
        },
        card::{ActivatedAbilityDefinition, LoyaltyCost, SpellProfile},
        game_object::{ObjectId, PermanentId, PlayerId, Target},
        mana::{Color, ManaCost},
        payment::{How, Toward},
        permanent::CounterKind,
        permission::{LeaveStack, PlayCost, PlayKeyword},
        predicate::CardPredicate,
        zone::{ZoneSet, ZoneType},
    },
};
use serde::Serialize;
use std::{borrow::Cow, collections::HashMap};

fn pips(cost: &ManaCost) -> Result<Program, PolicyInputError> {
    #[derive(Serialize)]
    #[serde(rename = "ManaCost")]
    struct Pips<'a> {
        cost: &'a [u8; 7],
        mana_value: u8,
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        hybrid: &'a [[Color; 2]],
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        x: u8,
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        phyrexian: [u8; 5],
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        phyrexian_any: u8,
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        any_mana: u8,
    }
    program(&Pips {
        cost: &cost.cost,
        mana_value: cost.mana_value,
        hybrid: &cost.hybrid,
        x: cost.x,
        phyrexian: cost.phyrexian,
        phyrexian_any: cost.phyrexian_any,
        any_mana: cost.any_mana,
    })
}

fn life_payment(cost: &ManaCost, action: &Action) -> Result<Program, PolicyInputError> {
    let Action::ChooseMode { mode, .. } = action else {
        return Err(unsupported(action));
    };
    let paid = LifePayment::for_mode(cost, *mode).ok_or_else(|| unsupported(action))?;
    let mut text = program(&PaymentCost::Life(LifePayment::LIFE))?;
    append_term(&mut text, pips(&cost.less(&paid.pip.remaining(cost)))?);
    Ok(text)
}

fn tap_payment(paid: TapPayment, cost: &ManaCost) -> Result<Program, PolicyInputError> {
    match paid.pip {
        CostPip::Fixed { color } => program(&(paid.toward, color)),
        CostPip::Hybrid { hybrid } => program(&(paid.toward, hybrid)),
        CostPip::Phyrexian { .. } | CostPip::PhyrexianAny { .. } => {
            let mut text = program(&paid.toward)?;
            append_term(&mut text, pips(&cost.less(&paid.remaining(cost)))?);
            Ok(text)
        }
    }
}

fn resolution_cost(component: &CostComponent) -> Result<PaymentCost, PolicyInputError> {
    match component {
        CostComponent::Mana { cost, help } if help.waterbend > 0 => {
            Ok(PaymentCost::waterbend(cost.generic()))
        }
        CostComponent::Mana { cost, .. } => {
            let mut cost = cost.clone();
            cost.purpose = Default::default();
            Ok(PaymentCost::Mana(cost))
        }
        CostComponent::Discard => Ok(PaymentCost::Discard),
        CostComponent::DiscardAtRandom => Ok(PaymentCost::DiscardAtRandom),
        CostComponent::RevealChosen => Ok(PaymentCost::RevealChosen),
        CostComponent::DiscardHand => Ok(PaymentCost::DiscardHand),
        CostComponent::DiscardMatching(predicate) => {
            Ok(PaymentCost::DiscardMatching(predicate.clone()))
        }
        CostComponent::Life(life) => Ok(PaymentCost::Life(*life)),
        CostComponent::OpponentGainsLife(life) => Ok(PaymentCost::OpponentGainsLife(*life)),
        CostComponent::LifeForMana(_) => Ok(PaymentCost::Life(LifePayment::LIFE)),
        CostComponent::RemovePlayerCounters(kind, count) => Ok(PaymentCost::RemoveCounters {
            from: ObjectSelector::you(),
            kind: Some(*kind),
            count: *count,
        }),
        CostComponent::GetCounters(kind, count) => Ok(PaymentCost::GetCounters {
            kind: *kind,
            count: *count,
        }),
        CostComponent::Blight(count) => Ok(PaymentCost::Blight(*count)),
        CostComponent::Sacrifice(cost, _) => Ok(PaymentCost::Sacrifice(cost.clone())),
        CostComponent::ReturnToHand(cost, _) => Ok(PaymentCost::ReturnToHand(cost.clone())),
        CostComponent::Tap(cost, toward) => Ok(PaymentCost::Tap(cost.clone(), *toward)),
        CostComponent::TapPower { power, toward, .. } => Ok(PaymentCost::TapPower {
            power: (*power).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            toward: *toward,
        }),
        CostComponent::ExileTotalManaValue {
            predicate, another, ..
        } => Ok(PaymentCost::ExileTotalManaValueX {
            predicate: (**predicate).clone(),
            another: *another,
        }),
        CostComponent::SacrificePower { power } => Ok(PaymentCost::SacrificePower {
            power: (*power).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        }),
        CostComponent::Exile { what, linked } => Ok(PaymentCost::Exile {
            what: what.clone(),
            linked: *linked,
        }),
        CostComponent::ExileFromHand { predicate, .. } => {
            Ok(PaymentCost::ExileFromHand(predicate.clone()))
        }
        CostComponent::Unattach(predicate) => Ok(PaymentCost::Unattach(predicate.clone())),
        CostComponent::ExileFromGraveyard {
            predicate,
            remaining,
        } => Ok(PaymentCost::ExileFromGraveyard {
            predicate: predicate.clone(),
            count: *remaining,
        }),
        CostComponent::ExileFromGraveyardSymbols {
            predicate,
            color,
            min_symbols,
            ..
        } => Ok(PaymentCost::ExileFromGraveyardSymbols {
            predicate: predicate.clone(),
            color: *color,
            min_symbols: *min_symbols,
        }),
        CostComponent::CollectEvidence {
            min_value,
            linked: false,
            ..
        } => Ok(PaymentCost::CollectEvidence(*min_value)),
        CostComponent::CollectEvidence {
            min_value,
            linked: true,
            ..
        } => Ok(PaymentCost::CollectEvidenceLinked(*min_value)),
        CostComponent::ExileFromGraveyardCardTypes {
            predicate,
            min_types,
            ..
        } => Ok(PaymentCost::ExileFromGraveyardCardTypes {
            predicate: predicate.clone(),
            min_types: *min_types,
        }),
        CostComponent::Craft {
            predicate,
            min,
            slots,
            ..
        } => Ok(PaymentCost::Craft {
            predicate: predicate.clone(),
            min: *min,
            slots: slots.clone(),
        }),
        CostComponent::Forage { .. } => Ok(PaymentCost::Forage),
        CostComponent::Behold {
            predicate,
            remaining,
            exile,
            ..
        } => Ok(PaymentCost::Behold {
            predicate: (**predicate).clone(),
            count: *remaining,
            exile: *exile,
        }),
        CostComponent::BeholdChosenType {
            predicate, count, ..
        } => Ok(PaymentCost::BeholdChosenType {
            predicate: (**predicate).clone(),
            count: *count,
        }),
        CostComponent::Choose(clause) => Ok(PaymentCost::Choose(clause.clone())),
        CostComponent::Reveal(predicate) => Ok(PaymentCost::Reveal((**predicate).clone())),
        CostComponent::RemoveCounters {
            from,
            kind,
            remaining,
            ..
        } => Ok(PaymentCost::RemoveCounters {
            from: from.clone(),
            kind: *kind,
            count: *remaining,
        }),
        CostComponent::RemoveSourceCounters(kind, count) => Ok(PaymentCost::RemoveCounters {
            from: ObjectSelector::This,
            kind: Some(*kind),
            count: (*count).clamp(0, i32::from(u16::MAX)) as u16,
        }),
        CostComponent::AddCounters(kind, count) => Ok(PaymentCost::AddCounters {
            kind: *kind,
            count: *count,
        }),
        CostComponent::Loyalty(delta) => Ok(PaymentCost::Loyalty(LoyaltyCost::Fixed(
            (*delta).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ))),
        CostComponent::Source(how) => Ok(PaymentCost::Object {
            what: ObjectSelector::This,
            how: *how,
        }),
        CostComponent::Grantor(_, how) => Ok(PaymentCost::Object {
            what: ObjectSelector::Grantor,
            how: *how,
        }),
        CostComponent::AnyOf(branches) => {
            let options = branches
                .iter()
                .map(|branch| {
                    let parts = branch
                        .iter()
                        .map(resolution_cost)
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut iter = parts.into_iter();
                    Ok(match (iter.next(), iter.next()) {
                        (Some(single), None) => single,
                        (first, second) => {
                            PaymentCost::All(first.into_iter().chain(second).chain(iter).collect())
                        }
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(PaymentCost::AnyOf(options))
        }
        CostComponent::TapPays { .. } => {
            Err(PolicyInputError::projection("unknown resolving cost"))
        }
    }
}

fn public_cost_component(component: &CostComponent) -> CostComponent {
    match component {
        CostComponent::Mana { cost, help } => {
            let mut cost = cost.clone();
            cost.purpose = Default::default();
            let mut help = *help;
            help.delve = None;
            CostComponent::Mana { cost, help }
        }
        CostComponent::AnyOf(branches) => CostComponent::AnyOf(
            branches
                .iter()
                .map(|branch| branch.iter().map(public_cost_component).collect())
                .collect(),
        ),
        other => other.clone(),
    }
}

fn resolution_costs(payment: &PaymentProgress) -> Result<Program, PolicyInputError> {
    // Use the printed payment vocabulary for the parts still owed.
    let costs = payment
        .owed
        .iter()
        .map(resolution_cost)
        .collect::<Result<Vec<_>, _>>()?;
    program(&costs)
}

impl<'game> Projection<'game> {
    fn announced_ability(
        &mut self,
        player: PlayerId,
        definition: Option<crate::state::card::CardDefId>,
        program: Program,
        x: i32,
    ) -> usize {
        self.node(
            NodeData::Effect(EffectNode {
                viewer_controls: (player == self.view.viewer).into(),
                stack_depth: 0,
                x,
            }),
            definition,
            program,
        )
    }

    fn activation_effects<'a>(
        &self,
        source: ActivationSource,
        ability: &'a ActivatedAbilityDefinition,
    ) -> Cow<'a, AbilityProgram> {
        match source {
            ActivationSource::Card(card) => self
                .view
                .game
                .card_activation_effects(self.view.game.state.object_of(card), ability),
            ActivationSource::Permanent(_) => Cow::Borrowed(&ability.effects),
        }
    }

    fn activation_program(
        &self,
        source: ActivationSource,
        ability: &ActivatedAbilityDefinition,
        effective_cost: Option<ManaCost>,
    ) -> Result<Program, PolicyInputError> {
        let mut public = public_activation(ability);
        if let Cow::Owned(bound) = self.activation_effects(source, ability) {
            public.effects = bound;
        }
        if let Some(mut cost) = effective_cost {
            cost.purpose = public.mana_cost.purpose;
            public.mana_cost = cost;
        }
        // Match the complete catalog span so printed and live text intern together.
        let mut body = program(&public)?;
        body.insert(
            0,
            (TokenKind::ProgramKind as u16, ProgramKind::Activated as i32),
        );
        Ok(body)
    }

    fn announce_activation(
        &mut self,
        player: PlayerId,
        source: ActivationSource,
        text: Program,
        x: i32,
    ) -> usize {
        let object = self.view.game.activation_object(source);
        let definition = object.and_then(|id| self.view.object_reference(id).definition);
        let node = self.announced_ability(
            player,
            definition.map(crate::state::card::CardDefId),
            text,
            x,
        );
        if let Some(object) = object {
            self.object_edge(node, object, (EdgeKind::Source, None));
        }
        self.ask_on(node);
        node
    }

    /// The spell being cast is the stack object it became when announced
    /// (CR 601.2a): the top of the stack, already showing each choice made
    /// for it. The question is asked on that node.
    fn announce(&mut self, object: ObjectId) -> Result<usize, PolicyInputError> {
        let node = *self
            .targets
            .get(&Target::StackSpell(object))
            .ok_or_else(|| PolicyInputError::projection("announced spell is not on the stack"))?;
        self.ask_on(node);
        Ok(node)
    }

    fn spell_targeting<'a>(
        &mut self,
        targeting: &'a SpellTargeting,
    ) -> Result<Instructions<'a>, PolicyInputError> {
        self.announce(targeting.object)?;
        Ok(Instructions::bound(&targeting.bound))
    }

    // A scavenge preview replaces its symbolic amount as mana is paid.
    // Its prompt and target spans must use the same current instructions.
    fn activation_text<'a>(
        bound: &'a crate::state::bound_program::BoundProgram,
        effects: &'a Cow<'_, AbilityProgram>,
    ) -> Result<(Program, Instructions<'a>), PolicyInputError> {
        if let Cow::Owned(AbilityProgram::Effects(body)) = effects {
            return Ok((
                program(body)?,
                Instructions::whole(bound, Cow::Borrowed(body)),
            ));
        }
        Ok((program(&bound.displayed())?, Instructions::bound(bound)))
    }

    fn activation_targeting<'a>(
        &mut self,
        t: &'a ActivatedTargeting,
        effects: &'a Cow<'_, AbilityProgram>,
    ) -> Result<Instructions<'a>, PolicyInputError> {
        let (body, text) = Self::activation_text(&t.bound, effects)?;
        let node = self.announce_activation(t.player, t.source, body, t.x);
        // The announced Equipment stays attached until payment (CR 601.2h);
        // the node keeps which one was chosen.
        for object in t.spent.paid_as(How::Unattached) {
            if let Some(&equipment) = self.cards.get(&object) {
                self.context
                    .push((answer(AnswerLabel::Selected), equipment));
            }
        }
        self.bind(
            node,
            &text,
            &t.targets.answers.chosen,
            &t.targets.answers.clauses,
            &t.targets.answers.divisions,
        )?;
        Ok(text)
    }

    /// The placing trigger whose announced amounts are being divided.
    fn trigger_targeting(
        &mut self,
        divisions: &[i32],
    ) -> Result<Instructions<'game>, PolicyInputError> {
        let game = self.view.game;
        let trigger = game
            .state
            .trigger_placement
            .as_ref()
            .and_then(|placement| placement.placing.as_ref())
            .ok_or_else(|| PolicyInputError::projection("division without a placing trigger"))?;
        let rule = game
            .pending_trigger_rule(trigger)
            .ok_or_else(|| PolicyInputError::projection("missing trigger rule"))?;
        let node = self.pending_trigger(trigger, rule)?;
        self.ask_on(node);
        let text = Instructions::bound(&trigger.bound);
        self.bind(
            node,
            &text,
            &trigger.targets.answers.chosen,
            &trigger.targets.answers.clauses,
            divisions,
        )?;
        Ok(text)
    }

    fn play_offer(
        &self,
        object: ObjectId,
        profile: SpellProfile,
        role: Option<Word>,
        permission: Option<(&PlayGrant, PlayerId)>,
    ) -> Result<(Program, Option<usize>), PolicyInputError> {
        let (definition, face) = default_content_pack()
            .spell_printing(&self.view.game.state[object], profile)
            .ok_or_else(|| PolicyInputError::projection("missing offered face"))?;
        let mut operands = literal(role, program(&face.spell_effects)?);
        // The focus stays on the physical card, even when the offered back
        // face has its own catalog embedding and no spell instructions.
        let face_word = if profile == SpellProfile::BackFace {
            Some((TokenKind::DefinitionRef as u16, definition.0 as i32))
        } else {
            inset_word(profile)
        };
        if let Some(word) = face_word {
            append_term(
                &mut operands,
                literal(Some(TextTerm::Face.word()), vec![word]),
            );
        }
        if let Some((grant, caster)) = permission {
            append_term(
                &mut operands,
                literal(
                    Some(TextTerm::Permission.word()),
                    self.permission_program(grant, caster, face)?,
                ),
            );
        }
        Ok((operands, Some(self.card(object)?)))
    }

    fn cast_during_resolution(
        &mut self,
        suspended: &SuspendedResolution,
        offer: &CastOffer,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::CastSpell);
        let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
        let zones = match &offer.cards {
            OfferedCards::Zone(zone) => ZoneSet::single(*zone),
            OfferedCards::Objects(objects) => {
                let mut zones = ZoneSet::EMPTY;
                for (object, zone) in self.view.game.live_cast_objects(objects) {
                    zones = zones.union(ZoneSet::single(zone));
                    if let Some(&card) = self.cards.get(&object) {
                        self.context.push((answer(AnswerLabel::From), card));
                    }
                }
                zones
            }
            OfferedCards::Library(objects) => {
                self.inspected_cards(node, objects)?;
                ZoneSet::single(ZoneType::Library)
            }
            OfferedCards::ExiledWith { source, owner } => {
                if let Some(&creator) = self.cards.get(&source.creator) {
                    self.context.push((answer(AnswerLabel::From), creator));
                }
                if !owner.is_any() {
                    let caster = suspended.decision.player();
                    for player in self.view.game.players_starting_with_active() {
                        if owner.includes(caster, player) {
                            let target = self.target(Target::Player(player));
                            self.context.push((answer(AnswerLabel::Owner), target));
                        }
                    }
                }
                ZoneSet::single(ZoneType::Exile)
            }
        };
        let CastOffer {
            predicate,
            below,
            budget,
            remaining,
            cost,
            ..
        } = offer;
        // The ask says whether mana is paid at all; each offer states its price.
        let free = *cost == PlayCost::WithoutPayingManaCost;
        let mut listed = zones.iter();
        let first = listed.next().unwrap_or(ZoneType::Exile);
        self.ask_text = if listed.next().is_none() {
            program(&(first, predicate, below, budget, remaining, free))?
        } else {
            program(&(zones, predicate, below, budget, remaining, free))?
        };
        let nonmana_price = matches!(cost, PlayCost::PayCountersManaValue(_) | PlayCost::Discard);
        if nonmana_price {
            self.ask_text.extend(program(cost)?);
        }
        let mut decline = match &offer.leftover {
            Leftover::Stay => Vec::new(),
            Leftover::Hand => program(&ZoneType::Hand)?,
            Leftover::Bottom(objects) => {
                for object in objects {
                    if let Some(&card) = self.cards.get(object) {
                        self.context.push((answer(AnswerLabel::Selected), card));
                    }
                }
                program(&(LibraryEnd::Bottom, true))?
            }
        };
        if !offer.if_none_cast.is_empty() {
            decline.extend(effect_program(&offer.if_none_cast)?);
        }
        let decline = literal(Some(TextTerm::Decline.word()), decline);
        let game = self.view.game;
        self.offers(actions, |view, action| match action {
            Action::SelectCard { object, .. } | Action::CastSpell { object, .. } => {
                let player = action.player();
                let profile = action.spell_profile();
                let cast = offer
                    .cast_choices(&game.state[*object], profile)
                    .ok_or_else(|| unsupported(action))?;
                let free = cast.alternative == Some(crate::flow::game::CastAlternative::Free);
                let role = if free {
                    Some(TextTerm::Free.word())
                } else {
                    Some(TextTerm::CastSpell.word())
                };
                let (mut operands, focus) = view.play_offer(*object, profile, role, None)?;
                if let Some(payment) = nonmana_price
                    .then(|| game.cast_nonmana(*object, &cast))
                    .flatten()
                {
                    append_term(
                        &mut operands,
                        literal(Some(TextTerm::PayCost.word()), program(&payment)?),
                    );
                }
                // Waiving the mana cost still leaves taxes and additional costs (CR 118.9d).
                if let Some(cost) = game
                    .fixed_cast_price(player, *object, &cast)
                    .filter(|cost| !(free || nonmana_price) || cost.mana_value != 0)
                {
                    append_term(
                        &mut operands,
                        literal(Some(TextTerm::PayCost.word()), pips(&cost)?),
                    );
                }
                if !offer.after_cast.is_empty() {
                    append_term(
                        &mut operands,
                        literal(
                            Some(TextTerm::AfterCast.word()),
                            effect_program(&offer.after_cast)?,
                        ),
                    );
                }
                if cast.leave_stack == LeaveStack::ExileInsteadOfGraveyard {
                    append_term(
                        &mut operands,
                        literal(
                            Some(TextTerm::Permission.word()),
                            exile_instead_of_graveyard()?,
                        ),
                    );
                }
                if cast.leave_stack == LeaveStack::BottomOfLibraryInsteadOfGraveyard {
                    append_term(
                        &mut operands,
                        literal(
                            Some(TextTerm::Permission.word()),
                            bottom_of_library_instead_of_graveyard()?,
                        ),
                    );
                }
                Ok((operands, focus))
            }
            Action::PlayLand {
                object, profile, ..
            } => view.play_offer(*object, *profile, Some(TextTerm::PlayLand.word()), None),
            Action::Decline { .. } => Ok((decline.clone(), None)),
            _ => Err(unsupported(action)),
        })
    }

    fn payment_subject(
        &mut self,
        player: PlayerId,
        payment: &Payment,
    ) -> Result<usize, PolicyInputError> {
        let node = match &payment.operation {
            Operation::Spell { object, .. } => {
                let node = self.announce(*object)?;
                if let Some(spell) = self.view.game.spell_on_stack(*object) {
                    for grant in spell.announced_costs.grants() {
                        self.object_edge(node, grant.source, answer(AnswerLabel::From));
                    }
                }
                node
            }
            Operation::Activation {
                bound,
                ability,
                source,
                x,
                answers,
                ..
            } => {
                let TargetAnswers {
                    chosen: targets,
                    clauses: target_req_indices,
                    divisions: target_divisions,
                    ..
                } = answers;
                let effects = self.activation_effects(*source, ability);
                let (body, text) = Self::activation_text(bound, &effects)?;
                let node = self.announce_activation(player, *source, body, *x);
                self.bind(node, &text, targets, target_req_indices, target_divisions)?;
                node
            }
        };
        self.cost_objects(node, &payment.receipt)?;
        if matches!(
            payment.owed.first(),
            Some(CostComponent::ExileTotalManaValue { .. })
        ) {
            for object in payment.receipt.paid_as(How::Exiled) {
                self.object_edge(node, object, answer(AnswerLabel::Selected));
            }
        }
        for object in payment.receipt.paid_as(How::Sacrificed) {
            self.object_edge(node, object, answer(AnswerLabel::Sacrificed));
        }
        for object in payment.receipt.paid_as(How::Returned) {
            self.object_edge(node, object, answer(AnswerLabel::Returned));
        }
        Ok(node)
    }

    fn tap_cost(
        &mut self,
        actions: &[Action],
        predicate: &CardPredicate,
        remaining: usize,
        toward: Toward,
    ) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::Tap);
        self.ask_text = program(&(predicate, toward))?;
        self.remaining = Some(remaining as i32);
        self.select_cards(actions, vec![TextTerm::Tap.word()], None)
    }

    fn mana_balance(&mut self, payer: PlayerId, cost: &ManaCost) -> Result<(), PolicyInputError> {
        // Keep the full owed cost in the ask. Show the active balance next to
        // the payer's pool without changing the ask or the offer operands.
        let mut balance = vec![AnswerLabel::Remaining.word()];
        balance.extend(pips(&self.view.game.unfunded_mana(payer, cost))?);
        self.nodes[self.targets[&Target::Player(payer)]]
            .programs
            .push(balance);
        Ok(())
    }

    fn announced_mana_payment(
        &mut self,
        player: PlayerId,
        payment: &Payment,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let (cost, _) = payment.mana();
        self.ask_text = pips(cost)?;
        self.mana_balance(player, cost)?;
        self.payment_subject(player, payment)?;
        if let CostComponent::TapPays { tapped, options } = &payment.owed[0] {
            self.ask_term = Some(AskTerm::TapPays);
            let focus = self.card(*tapped)?;
            return self.offers(actions, |_, action| {
                let Action::ChooseMode { mode, .. } = action else {
                    return Err(unsupported(action));
                };
                let paid = options
                    .iter()
                    .find(|paid| paid.mode() == *mode)
                    .ok_or_else(|| unsupported(action))?;
                Ok((tap_payment(*paid, cost)?, Some(focus)))
            });
        }

        self.ask_term = Some(AskTerm::Mana);
        let payments = self.view.game.published_help_taps(player, payment, actions);
        self.offers(actions, |projection, action| match action {
            Action::PayCost { .. } => {
                Ok((literal(Some(TextTerm::PayCost.word()), Vec::new()), None))
            }
            Action::ChooseMode { .. } => Ok((life_payment(cost, action)?, None)),
            Action::SelectCard { object, .. }
                if projection
                    .view
                    .game
                    .payment_help(player, payment)
                    .delve
                    .is_some() =>
            {
                Ok((
                    program(&(Toward::Delve, Color::Generic))?,
                    Some(projection.card(*object)?),
                ))
            }
            Action::WaterbendTap { permanent, .. } => {
                let options = payments
                    .get(*permanent)
                    .ok_or_else(|| unsupported(action))?;
                let mut text = Program::new();
                for &paid in options {
                    append_term(&mut text, tap_payment(paid, cost)?);
                }
                Ok((text, Some(projection.target(Target::Permanent(*permanent)))))
            }
            _ => projection.mana_ability_offer(action),
        })
    }

    fn component_offers(
        &mut self,
        component: &CostComponent,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        // RemoveCounters can carry the chosen object. A public join retains
        // the choice without putting an object ID into the token stream.
        if let CostComponent::RemoveCounters {
            from,
            kind,
            remaining,
            choosing_from,
            ..
        } = component
        {
            self.ask_term = Some(AskTerm::Counters);
            self.ask_text = program(&(from, kind))?;
            self.remaining = Some(i32::from(*remaining));
            if let Some(&target) = choosing_from.as_ref().and_then(|id| self.cards.get(id)) {
                self.context.push((answer(AnswerLabel::Selected), target));
            }
        } else if let CostComponent::ExileFromGraveyardSymbols {
            predicate,
            color,
            min_symbols,
            symbols,
        } = component
        {
            // The running tally is state, not ask text: it goes in `remaining`.
            self.ask_text = program(&CostComponent::ExileFromGraveyardSymbols {
                predicate: predicate.clone(),
                color: *color,
                min_symbols: *min_symbols,
                symbols: 0,
            })?;
            self.remaining = Some(i32::from(min_symbols.saturating_sub(*symbols)));
        } else if let CostComponent::CollectEvidence {
            min_value,
            value,
            linked,
        } = component
        {
            self.ask_text = program(&CostComponent::CollectEvidence {
                min_value: *min_value,
                value: 0,
                linked: *linked,
            })?;
            self.remaining = Some(i32::from(min_value.saturating_sub(*value)));
        } else if let CostComponent::ExileFromGraveyardCardTypes {
            predicate,
            min_types,
            types,
        } = component
        {
            self.ask_text = program(&CostComponent::ExileFromGraveyardCardTypes {
                predicate: predicate.clone(),
                min_types: *min_types,
                types: Default::default(),
            })?;
            self.remaining = Some(i32::from(min_types.saturating_sub(types.len() as u8)));
        } else if let CostComponent::Craft {
            predicate,
            min,
            slots,
            chosen,
        } = component
        {
            self.ask_text = program(&CostComponent::Craft {
                predicate: predicate.clone(),
                min: *min,
                slots: slots.clone(),
                chosen: 0,
            })?;
            let required = if slots.is_empty() {
                usize::from(*min)
            } else {
                slots.len()
            };
            self.remaining = Some(required.saturating_sub(usize::from(*chosen)) as i32);
        } else if let CostComponent::ExileFromHand { remaining, .. } = component {
            self.remaining = (*remaining > 1).then_some(i32::from(*remaining));
            self.ask_term = Some(AskTerm::ExileFromHand);
        } else if let CostComponent::ExileTotalManaValue { owed, .. } = component {
            // The running total is state, not ask text: it goes in `remaining`.
            self.ask_text = program(&resolution_cost(component)?)?;
            self.remaining = Some(i32::from(*owed));
        } else if matches!(component, CostComponent::Unattach(_)) {
            self.ask_term = Some(AskTerm::Unattach);
        } else {
            self.ask_text = program(&public_cost_component(component))?;
        }
        self.offers(actions, |projection, action| match action {
            Action::SelectCard { object, .. } => Ok((Vec::new(), Some(projection.card(*object)?))),
            Action::ChooseMode { mode, .. } => {
                let text = match component {
                    CostComponent::AnyOf(costs) => {
                        let branch: Vec<_> =
                            costs[*mode].iter().map(public_cost_component).collect();
                        program(&branch)?
                    }
                    CostComponent::BeholdChosenType { .. } => {
                        match projection.view.game.behold_type_option(*mode) {
                            Some(BeholdTypeOption::Type(name)) => program(&name)?,
                            Some(BeholdTypeOption::Group(_, [first, last])) => {
                                literal(Some(TextTerm::Group.word()), program(&(first, last))?)
                            }
                            None => return Err(unsupported(action)),
                        }
                    }
                    CostComponent::RemoveCounters {
                        choosing_from: Some(_),
                        ..
                    } => {
                        let candidate = CounterKind::ALL
                            .get(*mode)
                            .ok_or_else(|| unsupported(action))?;
                        program(candidate)?
                    }
                    _ => return Err(unsupported(action)),
                };
                Ok((text, None))
            }
            Action::Decline { .. } => {
                Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
            }
            Action::PayCost { .. }
                if matches!(
                    component,
                    CostComponent::ExileFromGraveyardSymbols { .. }
                        | CostComponent::CollectEvidence { .. }
                        | CostComponent::ExileFromGraveyardCardTypes { .. }
                        | CostComponent::Craft { .. }
                        | CostComponent::SacrificePower { .. }
                ) =>
            {
                Ok((literal(Some(TextTerm::PayCost.word()), Vec::new()), None))
            }
            _ => Err(unsupported(action)),
        })
    }

    fn resolution_payment(
        &mut self,
        payment: &PaymentProgress,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        if let Some(
            component @ (CostComponent::AnyOf(_)
            | CostComponent::BeholdChosenType { .. }
            | CostComponent::Exile { .. }
            | CostComponent::ExileFromGraveyard { .. }
            | CostComponent::CollectEvidence { .. }
            | CostComponent::RemoveCounters { .. }
            | CostComponent::Behold { .. }
            | CostComponent::Blight(_)
            | CostComponent::Choose(_)
            | CostComponent::Unattach(_)
            | CostComponent::Sacrifice(..)
            | CostComponent::SacrificePower { .. }
            | CostComponent::ReturnToHand(..)
            | CostComponent::Tap(..)),
        ) = payment.current()
        {
            return self.component_offers(component, actions);
        }
        // CR 702.94a: a miracle reveal asks about the miracle cost; nothing
        // is owed, and accepting reveals rather than pays.
        let miracle = payment.miracle_cost();
        if let Some(cost) = miracle {
            self.ask_term = Some(AskTerm::Miracle);
            self.ask_text = pips(cost)?;
        } else {
            self.ask_term = Some(AskTerm::MayPay);
            self.ask_text = resolution_costs(payment)?;
            if let Some(CostComponent::Mana { cost, .. }) = payment.current() {
                self.mana_balance(payment.player, cost)?;
            }
        }
        let paid = effect_program(&payment.if_paid)?;
        let declined = effect_program(&payment.if_declined)?;
        if let Some(target) = payment.counters_on_decline {
            let target = self.target(target);
            self.context
                .push((answer(AnswerLabel::CountersOnDecline), target));
        }
        self.offers(actions, |view, action| {
            let (role, focus) = match action {
                Action::Decline { .. } => {
                    let mut operands = literal(Some(TextTerm::Decline.word()), declined.clone());
                    if payment.counters_on_decline.is_some() {
                        append_term(
                            &mut operands,
                            literal(Some(TextTerm::CountersOnDecline.word()), Vec::new()),
                        );
                    }
                    return Ok((operands, None));
                }
                Action::PayCost { .. } => {
                    (miracle.is_none().then(|| TextTerm::PayCost.word()), None)
                }
                Action::ChooseMode { .. } => {
                    let Some(CostComponent::Mana { cost, .. }) = payment.current() else {
                        return Err(unsupported(action));
                    };
                    let mut text = life_payment(cost, action)?;
                    append_term(&mut text, paid.clone());
                    if payment.spends.is_some() {
                        append_term(&mut text, vec![TextTerm::OnceEachTurn.word()]);
                    }
                    return Ok((text, None));
                }
                Action::SelectCard { object, .. } => (None, Some(view.card(*object)?)),
                Action::WaterbendTap { permanent, .. } => (
                    Some(TextTerm::Waterbend.word()),
                    Some(view.target(Target::Permanent(*permanent))),
                ),
                _ => return view.mana_ability_offer(action),
            };
            let mut operands = literal(role, paid.clone());
            if payment.spends.is_some() {
                append_term(&mut operands, vec![TextTerm::OnceEachTurn.word()]);
            }
            Ok((operands, focus))
        })
    }

    fn mana_producer(&mut self, object: ObjectId, role: Relation) -> Option<usize> {
        let node = if let Some(&node) = self.cards.get(&object) {
            node
        } else {
            let reference = self.view.reference(object);
            if reference == Default::default() {
                return None;
            }
            self.reference_node(object, reference)
        };
        self.context.push((role, node));
        Some(node)
    }

    fn upfront_subject(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
        activation: &ManaUpfrontActivation,
    ) -> Result<usize, PolicyInputError> {
        // Payment can change the source's abilities. Show the terms the engine retained.
        let mut costs = Vec::new();
        if let Some(tap) = &activation.tap_cost {
            costs.push(PaymentCost::Tap(tap.clone(), Toward::Printed));
        }
        if activation.tap_source {
            costs.push(PaymentCost::source(How::Tapped));
        }
        if activation.discard_hand {
            costs.push(PaymentCost::DiscardHand);
        }
        if activation.exert_source {
            costs.push(PaymentCost::source(How::Exerted));
        }
        if let Some((kind, count)) = activation.remove_counters {
            costs.push(PaymentCost::RemoveCounters {
                from: ObjectSelector::This,
                kind: Some(kind),
                count,
            });
        }
        if let Some((kind, count)) = activation.add_counters {
            costs.push(PaymentCost::AddCounters { kind, count });
        }
        if activation.life.amount > 0 {
            costs.push(PaymentCost::Life(activation.life.amount));
        }
        if let Some(how) = activation.source_departure {
            costs.push(PaymentCost::source(how));
        }
        if activation.forage {
            costs.push(PaymentCost::Forage);
        }
        if let Some(min) = activation.collect_evidence {
            costs.push(PaymentCost::CollectEvidence(min));
        }
        if let Some(sacrifice) = &activation.sacrifice {
            costs.push(PaymentCost::Sacrifice(sacrifice.clone()));
        }
        if let Some(clause) = &activation.exile {
            costs.push(PaymentCost::Exile {
                what: ObjectSelector::Chosen {
                    clause: clause.clone(),
                    except: None,
                },
                linked: false,
            });
        }
        let terms = ActivatedAbilityDefinition {
            mana_cost: activation.mana_cost.clone(),
            costs,
            effects: std::iter::once(&activation.output)
                .chain(&activation.suffix)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        };
        let source = ActivationSource::Permanent(permanent);
        let text = self.activation_program(source, &terms, None)?;
        let node = self.announce_activation(
            player,
            source,
            text,
            activation.announced_x.map_or(0, i32::from),
        );
        self.cost_objects(node, &activation.chosen)?;
        for object in activation.graveyard_cards() {
            self.object_edge(node, object, answer(AnswerLabel::Selected));
        }
        for object in activation.sacrificed() {
            self.object_edge(node, object, answer(AnswerLabel::Sacrificed));
        }
        Ok(node)
    }

    fn mana_upfront(
        &mut self,
        suspended: &SuspendedResolution,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let Decision::ManaUpfront {
            player,
            permanent,
            activation,
            tap_remaining,
            departure_remaining,
            resume,
            ..
        } = &suspended.decision
        else {
            unreachable!("expected a mana activation fee");
        };
        self.upfront_subject(*player, *permanent, activation)?;
        self.interrupted_payment(*player, suspended, resume.as_deref())?;
        if activation.needs_x() {
            return self.announce_x(actions);
        }
        if *tap_remaining > 0 {
            let tap = activation.tap_cost.as_ref().expect("counted tap cost");
            return self.tap_cost(actions, &tap.predicate, *tap_remaining, Toward::Printed);
        }
        if let Some(clause) = activation
            .exile
            .as_ref()
            .filter(|_| *departure_remaining > 0)
        {
            self.remaining = Some(*departure_remaining as i32);
            return self.component_offers(
                &CostComponent::Exile {
                    what: ObjectSelector::Chosen {
                        clause: clause.clone(),
                        except: None,
                    },
                    linked: false,
                },
                actions,
            );
        }
        if *departure_remaining > 0 {
            let cost = activation.sacrifice.as_ref().expect("chosen sacrifice");
            self.ask_term = Some(AskTerm::Sacrifice);
            self.ask_text = program(&(&cost.predicate, cost.another, Toward::Printed))?;
            self.remaining = Some(*departure_remaining as i32);
            return self.offers(actions, |view, action| match action {
                Action::SelectCard { object, .. } => Ok((
                    literal(Some(TextTerm::Sacrifice.word()), Vec::new()),
                    Some(view.card(*object)?),
                )),
                _ => Err(unsupported(action)),
            });
        }

        if let Some(exiled) = suspended.decision.mana_forage_exiled() {
            return self.component_offers(&CostComponent::Forage { exiled }, actions);
        }
        if let Some(min_value) = suspended.decision.mana_evidence_threshold() {
            return self.component_offers(
                &CostComponent::CollectEvidence {
                    min_value,
                    value: self.view.game.mana_evidence_value(activation),
                    linked: false,
                },
                actions,
            );
        }
        self.ask_term = Some(AskTerm::Mana);
        self.ask_text = pips(&activation.mana_cost)?;
        self.mana_balance(*player, &activation.mana_cost)?;
        self.offers(actions, |view, action| match action {
            Action::PayCost { .. } => {
                Ok((literal(Some(TextTerm::PayCost.word()), Vec::new()), None))
            }
            Action::ChooseMode { .. } => Ok((life_payment(&activation.mana_cost, action)?, None)),
            _ => view.mana_ability_offer(action),
        })
    }

    fn interrupted_payment(
        &mut self,
        player: PlayerId,
        suspended: &SuspendedResolution,
        mut caller: Option<&Decision>,
    ) -> Result<(), PolicyInputError> {
        let holder = self.holder;
        let mut paying = false;
        // A mana activation can pay the fee of another activation. Keep
        // each balance with its own subject, including any outer spell.
        while let Some(decision) = caller.take() {
            let (node, cost) = match decision {
                Decision::ManaUpfront {
                    player,
                    permanent,
                    activation,
                    resume,
                    ..
                } => {
                    caller = resume.as_deref();
                    let node = self.upfront_subject(*player, *permanent, activation)?;
                    (node, pips(&activation.mana_cost)?)
                }
                Decision::Payment(payment) => {
                    let node = self.resolving_node(&suspended.execution, decision)?;
                    self.cost_objects(node, &payment.receipt)?;
                    self.context.push((answer(AnswerLabel::Resolving), node));
                    (node, resolution_costs(payment)?)
                }
                _ => break,
            };
            self.nodes[node].programs.push(cost);
            self.context.push((answer(AnswerLabel::Payment), node));
            paying = true;
        }
        if let Some((payer, payment, CostComponent::Mana { cost, .. })) = self.view.game.paying() {
            if payer == player {
                let node = self.payment_subject(player, payment)?;
                self.nodes[node].programs.push(pips(cost)?);
                self.context.push((answer(AnswerLabel::Payment), node));
                paying = true;
            }
        }
        self.holder = holder;
        if paying {
            let node = self.target(Target::Player(player));
            let NodeData::Player(seat) = &mut self.nodes[node].data else {
                unreachable!("player target");
            };
            seat.payer = 1;
        }
        Ok(())
    }

    fn mana_choice(
        &mut self,
        suspended: &SuspendedResolution,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let Decision::ManaChoice {
            player,
            choices,
            production,
            resume,
        } = &suspended.decision
        else {
            unreachable!("expected a mana choice");
        };
        self.ask_term = Some(AskTerm::AddMana);
        let source = match production {
            ManaProduction::Output { source, .. } | ManaProduction::Split { source, .. } => *source,
            ManaProduction::Bonus {
                source,
                tapped,
                produced,
                ..
            } => {
                self.mana_producer(*tapped, answer(AnswerLabel::Context));
                self.ask_text = program(produced)?;
                Some(*source)
            }
        };
        if let Some(holder) = source.and_then(|id| self.replacement_object(id)) {
            self.ask_on(holder);
        }
        self.interrupted_payment(*player, suspended, resume.as_deref())?;
        self.offers(actions, |_, action| {
            let Action::ChooseMode { mode, .. } = action else {
                return Err(unsupported(action));
            };
            let mana = choices.get(*mode).ok_or_else(|| unsupported(action))?;
            Ok((program(mana)?, None))
        })
    }

    fn mana_ability_offer(
        &mut self,
        a: &Action,
    ) -> Result<(Program, Option<usize>), PolicyInputError> {
        let (role, body, focus) = match a {
            Action::ActivateCardAbility {
                object,
                ability_index,
                player,
            } => {
                let game = self.view.game;
                let card = game.state.card_of(*object).ok_or_else(|| unsupported(a))?;
                let ability = game
                    .card_ability_in_zone(*player, card, *ability_index)
                    .ok_or_else(|| unsupported(a))?;
                let cost = game.card_activation_cost(*player, card, &ability);
                (
                    Some(TextTerm::ActivateAbility.word()),
                    self.activation_program(ActivationSource::Card(card), &ability, Some(cost))?,
                    Some(self.card(*object)?),
                )
            }
            Action::PayLifeToAddMana { .. } => (
                Some(TextTerm::PayLifeToAddMana.word()),
                pips(&ManaCost::parse("C"))?,
                None,
            ),
            Action::TapForMana { permanent, .. } => (
                Some(TextTerm::Tap.word()),
                vec![],
                Some(self.target(Target::Permanent(*permanent))),
            ),
            Action::ActivateAbility {
                permanent,
                ability_index,
                ..
            } => {
                let chars = self.view.game.characteristics(*permanent);
                let ability = &chars.activated_abilities[*ability_index];
                let source = self.target(Target::Permanent(*permanent));
                let body = self.activation_program(
                    ActivationSource::Permanent(*permanent),
                    ability,
                    None,
                )?;
                let focus = if ability.has_grantor_cost() {
                    let grant = ability
                        .acquired
                        .and_then(|grant| grant.attachment)
                        .ok_or_else(|| {
                            PolicyInputError::projection("missing activation grantor")
                        })?;
                    let grantor = self.card(grant.grantor)?;
                    let node = self.announced_ability(a.player(), None, body.clone(), 0);
                    self.edge(node, source, (EdgeKind::Source, None));
                    self.edge(node, grantor, answer(AnswerLabel::Grantor));
                    node
                } else {
                    source
                };
                (Some(TextTerm::ActivateAbility.word()), body, Some(focus))
            }
            _ => return Err(unsupported(a)),
        };
        Ok((literal(role, body), focus))
    }

    pub(super) fn offers(
        &mut self,
        actions: &[Action],
        mut read: impl FnMut(&mut Self, &Action) -> Result<(Program, Option<usize>), PolicyInputError>,
    ) -> Result<(), PolicyInputError> {
        for native in actions {
            let offer = read(self, native)?;
            self.offers.push(offer);
        }
        Ok(())
    }

    /// `prices` is a Tiered spell's additional cost per bullet (CR 702.183),
    /// shown ahead of the bullet's effect; empty for an ordinary modal choice.
    fn modes(
        &mut self,
        actions: &[Action],
        modes: &[Vec<Effect>],
        prices: &[ManaCost],
        escalate: Option<&PaymentCost>,
        pawprints: &[u8],
    ) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::Modal);
        self.offers(actions, |_, action| {
            Ok((
                match action {
                    Action::ChooseMode { mode, .. } => {
                        let mut text = match prices.get(*mode) {
                            Some(price) => pips(price)?,
                            None => Program::new(),
                        };
                        if let Some(weight) = pawprints.get(*mode) {
                            text.push((TokenKind::Integer as u16, i32::from(*weight)));
                        }
                        if let Some(cost) = escalate {
                            append_term(&mut text, program(cost)?);
                        }
                        text.extend(effect_program(&modes[*mode])?);
                        text
                    }
                    Action::Decline { .. } => literal(Some(TextTerm::Decline.word()), Vec::new()),
                    _ => return Err(unsupported(action)),
                },
                None,
            ))
        })
    }

    fn announce_x(&mut self, actions: &[Action]) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::X);
        self.offers(actions, |_, action| match action {
            Action::ChooseMode { mode, .. } => Ok((program(mode)?, None)),
            _ => Err(unsupported(action)),
        })
    }

    fn choose_target(
        &mut self,
        actions: &[Action],
        text: &Instructions<'_>,
        requirement: usize,
    ) -> Result<(), PolicyInputError> {
        self.ask_target(text, text.cursor(requirement)?)?;
        self.target_offers(actions)
    }

    fn ask_target(
        &mut self,
        text: &Instructions<'_>,
        requirement: crate::state::bound_program::ClauseId,
    ) -> Result<(), PolicyInputError> {
        let holder = self.holder.expect("targets belong to a spell or ability");
        let (span, slot) = text.binding(requirement, &self.nodes[holder].programs[0])?;
        self.ask_slot = slot;
        self.ask_span = Some(span);
        Ok(())
    }

    fn divide_targets(
        &mut self,
        actions: &[Action],
        text: &Instructions<'_>,
        requirement: usize,
        target: Target,
        remaining: i32,
    ) -> Result<(), PolicyInputError> {
        (self.ask_text, self.ask_slot) = text.prompt(text.cursor(requirement)?)?;
        self.remaining = Some(remaining);
        self.ask_term = Some(AskTerm::Division);
        let focus = self.target(target);
        self.context.push((answer(AnswerLabel::Recipient), focus));
        self.offers(actions, |_, action| {
            let Action::ChooseMode { mode, .. } = action else {
                return Err(unsupported(action));
            };
            let amount = *mode as i32;
            Ok((number(amount), None))
        })
    }

    fn retarget(
        &mut self,
        object: &Retargeted,
        chosen: &[Target],
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        let item = game
            .retargeted_stack_object(object)
            .ok_or_else(|| PolicyInputError::projection("missing retarget subject"))?;
        let copy_face = match object {
            Retargeted::Copy(copy) => copy.face.as_ref(),
            Retargeted::Stack(_) => None,
        };
        let text = Instructions::stack(item);
        let node = match object {
            Retargeted::Stack(target) => self.targets[target],
            Retargeted::Copy(copy) => {
                let node = self.stack_node(item, 0, copy_face)?;
                let original = copy.original();
                if game.stack_index_of(original).is_some() {
                    self.edge(node, self.targets[&original], (EdgeKind::Source, None));
                }
                self.stack_links(node, item, &text)?;
                node
            }
        };
        let slot = chosen.len();
        let inherited = item
            .targets()
            .get(slot)
            .copied()
            .ok_or_else(|| PolicyInputError::projection("missing inherited target"))?;
        let clause = |slot: usize| {
            item.answers()
                .clauses
                .get(slot)
                .copied()
                .ok_or_else(|| PolicyInputError::projection("missing inherited clause"))
        };
        let mut bind = |slot, target, label| {
            self.bind_target(
                node,
                &text,
                clause(slot)?,
                target,
                answer(label),
                item.target_divisions().get(slot),
            )
        };
        bind(slot, inherited, AnswerLabel::Inherited)?;
        for (slot, &target) in chosen.iter().enumerate() {
            bind(slot, target, AnswerLabel::Selected)?;
        }
        self.ask_on(node);
        self.ask_target(&text, clause(slot)?)?;
        self.offers(actions, |view, action| {
            let (role, target) = match action {
                Action::ChooseTarget { target, .. } => (None, *target),
                Action::Decline { .. } => (Some(TextTerm::Inherited.word()), inherited),
                _ => return Err(unsupported(action)),
            };
            Ok((literal(role, Vec::new()), Some(view.target(target))))
        })
    }

    fn target_offers(&mut self, actions: &[Action]) -> Result<(), PolicyInputError> {
        self.offers(actions, |view, action| match action {
            Action::ChooseTarget { target, .. } => Ok((Vec::new(), Some(view.target(*target)))),
            Action::Decline { .. } => {
                Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
            }
            _ => Err(unsupported(action)),
        })
    }

    fn select_cards(
        &mut self,
        actions: &[Action],
        take: Program,
        finish: Option<Program>,
    ) -> Result<(), PolicyInputError> {
        self.offers(actions, |view, action| match action {
            Action::SelectCard { object, .. } => Ok((take.clone(), Some(view.card(*object)?))),
            Action::Decline { .. } => {
                Ok((finish.clone().ok_or_else(|| unsupported(action))?, None))
            }
            _ => Err(unsupported(action)),
        })
    }

    fn learn(&mut self, actions: &[Action], player: PlayerId) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::Learn);
        let learner = self.target(Target::Player(player));
        self.context.push((answer(AnswerLabel::From), learner));
        let draw = effect_program(&[Effect::draw_cards(1.into())])?;
        let hand = program(&ZoneType::Hand)?;
        self.offers(actions, |view, action| {
            let (operand, focus) = match action {
                Action::LearnDiscard { object, .. } => (
                    literal(Some(TextTerm::Discard.word()), draw.clone()),
                    Some(view.card(*object)?),
                ),
                Action::LearnTakeLesson { object, .. } => (
                    literal(Some(TextTerm::LearnTakeLesson.word()), hand.clone()),
                    Some(view.card(*object)?),
                ),
                Action::Decline { .. } => {
                    (literal(Some(TextTerm::Decline.word()), Vec::new()), None)
                }
                _ => return Err(unsupported(action)),
            };
            Ok((operand, focus))
        })
    }

    fn inspected_cards(
        &mut self,
        node: usize,
        looked: &[ObjectId],
    ) -> Result<(), PolicyInputError> {
        for (rank, &object) in looked.iter().enumerate() {
            let card = self.card(object)?;
            self.edge(node, card, answer(AnswerLabel::Looked)).slot = rank;
        }
        Ok(())
    }

    fn scry(
        &mut self,
        node: usize,
        actions: &[Action],
        looked: &[ObjectId],
        top: &[ObjectId],
        bottom: &[ObjectId],
    ) -> Result<(), PolicyInputError> {
        self.ask_term = Some(AskTerm::Scry);
        self.inspected_cards(node, looked)?;
        let top_word = program(&LibraryEnd::Top)?;
        let bottom_word = program(&LibraryEnd::Bottom)?;
        for (draft, destination, to_bottom) in
            [(top, &top_word, false), (bottom, &bottom_word, true)]
        {
            if draft.is_empty() {
                continue;
            }
            let span = self.instruction_span(node, destination.clone());
            for (index, &object) in draft.iter().enumerate() {
                let card = self.card(object)?;
                // The bottom draft is built deepest first. Both edges use draw order.
                let rank = if to_bottom {
                    draft.len() - 1 - index
                } else {
                    index
                };
                self.instruction_edge(node, span, answer(AnswerLabel::Order), card, rank);
            }
        }
        self.offers(actions, |view, action| {
            let Action::ScryCard {
                object, to_bottom, ..
            } = action
            else {
                return Err(unsupported(action));
            };
            let destination = if *to_bottom { &bottom_word } else { &top_word };
            Ok((destination.clone(), Some(view.card(*object)?)))
        })
    }

    fn pending_trigger(
        &mut self,
        trigger: &PendingTrigger,
        rule: TriggerRule<'_>,
    ) -> Result<usize, PolicyInputError> {
        let node = self.announced_ability(
            trigger.controller,
            Some(self.view.game.pending_trigger_definition(trigger)),
            program(&trigger.shown(rule))?,
            trigger.x,
        );
        if let Some(source) = trigger.source_object() {
            self.object_edge(node, source, (EdgeKind::Source, None));
        }
        self.triggering_edge(node, trigger.context);
        Ok(node)
    }

    fn trigger_placement(
        &mut self,
        placement: &TriggerPlacement,
        kind: ActionSpaceKind,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        let rule = |trigger| {
            game.pending_trigger_rule(trigger)
                .ok_or_else(|| PolicyInputError::projection("missing trigger rule"))
        };
        let mut waiting = HashMap::new();
        for trigger in placement
            .remaining
            .iter()
            .filter(|t| placement.in_current_group(t))
        {
            let node = self.pending_trigger(trigger, rule(trigger)?)?;
            waiting.insert(trigger.id, node);
        }
        if let Some(trigger) = &placement.placing {
            let rule = rule(trigger)?;
            let node = self.pending_trigger(trigger, rule)?;
            self.ask_on(node);
            if kind == ActionSpaceKind::Modal {
                let modes = rule
                    .modes()
                    .ok_or_else(|| PolicyInputError::projection("missing trigger modes"))?;
                return self.modes(actions, &modes.modes, &[], None, &[]);
            }
            let text = Instructions::bound(&trigger.bound);
            self.bind(
                node,
                &text,
                &trigger.targets.answers.chosen,
                &trigger.targets.answers.clauses,
                &[],
            )?;
            return self.choose_target(actions, &text, trigger.targets.cursor);
        }
        self.ask_term = Some(AskTerm::Triggers);
        self.offers(actions, |_, action| {
            let Action::ChooseTrigger { trigger_id, .. } = action else {
                return Err(unsupported(action));
            };
            let node = waiting.get(trigger_id).copied().ok_or_else(|| {
                PolicyInputError::projection("offer names a trigger outside the group")
            })?;
            Ok((Program::new(), Some(node)))
        })
    }

    pub(super) fn decision(
        &mut self,
        kind: ActionSpaceKind,
        actions: &[Action],
    ) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        if let Some(opening) = game.state.opening() {
            self.ask_term = match opening.stage {
                OpeningStage::Declare => Some(AskTerm::Mulligan),
                OpeningStage::Bottom => {
                    self.remaining = Some(opening.remaining_to_bottom() as i32);
                    Some(AskTerm::Bottom)
                }
                OpeningStage::Enter => {
                    let mut entry = false;
                    let mut reveal = false;
                    for action in game
                        .action_space()
                        .into_iter()
                        .flat_map(|space| &space.actions)
                    {
                        match opening.choice(game, action) {
                            Some(OpeningChoice::Enter(_)) => entry = true,
                            Some(OpeningChoice::Reveal(_)) => reveal = true,
                            _ => {}
                        }
                    }
                    match (entry, reveal) {
                        (true, false) => Some(AskTerm::Battlefield),
                        (false, true) => Some(AskTerm::Revealed),
                        _ => None,
                    }
                }
                OpeningStage::Companion => None,
                OpeningStage::Exile => Some(AskTerm::ExileFromHand),
            };
            return self.offers(actions, |view, action| {
                let (role, focus) = match opening
                    .choice(game, action)
                    .ok_or_else(|| unsupported(action))?
                {
                    OpeningChoice::Keep => (Some(TextTerm::Kept.word()), None),
                    OpeningChoice::Mulligan => (Some(TextTerm::Mulligan.word()), None),
                    OpeningChoice::Bottom(card) => {
                        (Some(TextTerm::Bottom.word()), Some(view.card(card)?))
                    }
                    OpeningChoice::Enter(card) => {
                        (Some(TextTerm::Battlefield.word()), Some(view.card(card)?))
                    }
                    OpeningChoice::Companion(None) => (Some(TextTerm::Decline.word()), None),
                    OpeningChoice::Companion(Some(card)) | OpeningChoice::Reveal(card) => {
                        (Some(TextTerm::Revealed.word()), Some(view.card(card)?))
                    }
                    OpeningChoice::Exile(card) => (None, Some(view.card(card)?)),
                    OpeningChoice::Finish => (Some(TextTerm::Decline.word()), None),
                };
                Ok((literal(role, Vec::new()), focus))
            });
        }
        if let Some(suspended) = game.state.suspended_decision.as_ref() {
            match &suspended.decision {
                Decision::ChooseOption { options, .. } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.modes(actions, options, &[], None, &[])?;
                    self.ask_term = Some(AskTerm::ChooseOne);
                    return Ok(());
                }
                Decision::ChooseRoomDoor { .. } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::ChooseOne);
                    return self.offers(actions, |view, action| {
                        let (Action::UnlockDoor { object, door, .. }
                        | Action::LockDoor { object, door, .. }) = action
                        else {
                            return Err(unsupported(action));
                        };
                        let verb = match action {
                            Action::LockDoor { .. } => TextTerm::LockDoor,
                            _ => TextTerm::UnlockDoor,
                        };
                        Ok((
                            literal(
                                Some(verb.word()),
                                vec![super::designation_term(door.designation()).word()],
                            ),
                            Some(view.card(*object)?),
                        ))
                    });
                }
                Decision::Retarget { object, chosen, .. } => {
                    let node = self.resolving_node(&suspended.execution, &suspended.decision)?;
                    self.context.push((answer(AnswerLabel::Resolving), node));
                    return self.retarget(object, chosen, actions);
                }
                Decision::Vote { effects, .. } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    return self.select_cards(actions, effect_program(effects)?, None);
                }
                Decision::SelectObjects {
                    from,
                    pool,
                    selected,
                    min,
                    max,
                    effects,
                    if_declined,
                    distinct_names,
                    distinct_powers,
                    max_total_mana_value,
                    slots,
                    walk,
                    origin,
                    ..
                } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    // Cards looked at or revealed from the library show in
                    // order; a search shows the whole library as its owner's.
                    if suspended.decision.library_look().is_some() {
                        self.inspected_cards(node, pool)?;
                    }
                    let zones = from
                        .as_ref()
                        .map(SelectionDomain::whole_zones)
                        .unwrap_or_default();
                    let is_search = zones.iter().any(|source| source.zone == ZoneType::Library);
                    self.ask_term = if *distinct_names {
                        Some(AskTerm::DistinctNames)
                    } else if *distinct_powers {
                        Some(AskTerm::DistinctPowers)
                    } else if is_search {
                        Some(AskTerm::Library)
                    } else {
                        Some(AskTerm::SelectCards)
                    };
                    // A look at the library's top asks with its captured
                    // predicate, as a search asks with its zone's.
                    #[derive(serde::Serialize)]
                    #[serde(untagged)]
                    enum SearchZones {
                        One(ZoneType),
                        Several(Vec<ZoneType>),
                    }
                    let ask = (
                        from.as_ref().map(|domain| {
                            let sources = domain.sources();
                            let zones = match sources {
                                [source] => SearchZones::One(source.zone),
                                _ => SearchZones::Several(
                                    sources.iter().map(|source| source.zone).collect(),
                                ),
                            };
                            (zones, domain.predicate())
                        }),
                        min.saturating_sub(selected.len()),
                        max - selected.len(),
                    );
                    // The remaining total mana value and the slot predicates
                    // join the ask only when the selection has them, so other
                    // selections keep their encoding.
                    self.ask_text = if max_total_mana_value.is_none() && slots.is_none() {
                        program(&ask)?
                    } else {
                        let budget = max_total_mana_value.map(|limit| {
                            game.remaining_selection_mana_value(limit, selected).max(0)
                        });
                        program(&(ask, budget, slots.as_deref()))?
                    };
                    if let Some(card_type) = walk.as_ref().and_then(|walk| walk.card_type) {
                        self.ask_text.extend(program(&card_type)?);
                    }
                    if let Some(subtype) = walk.as_ref().and_then(|walk| walk.subtype.as_ref()) {
                        self.ask_text.extend(program(subtype)?);
                    }
                    for (index, from) in zones.iter().enumerate() {
                        if zones[..index].iter().any(|s| s.owner == from.owner) {
                            continue;
                        }
                        let owner = self.target(Target::Player(from.owner));
                        let role = if is_search {
                            answer(AnswerLabel::Owner)
                        } else {
                            answer(AnswerLabel::From)
                        };
                        self.context.push((role, owner));
                    }
                    for &object in selected {
                        let card = self.card(object)?;
                        self.context.push((answer(AnswerLabel::Selected), card));
                    }
                    // CR 101.4: earlier choosers' picks from public zones are
                    // known to the players still choosing; hand picks stay secret.
                    if *origin != SelectionOrigin::Hand {
                        for &object in walk.iter().flat_map(|walk| &walk.chosen) {
                            let card = self.card(object)?;
                            self.context.push((answer(AnswerLabel::Chosen), card));
                        }
                    }
                    let take = effect_program(effects)?;
                    let finish = if selected.is_empty() && !distinct_names {
                        literal(Some(TextTerm::Decline.word()), effect_program(if_declined)?)
                    } else {
                        literal(Some(TextTerm::Decline.word()), take.clone())
                    };
                    return self.select_cards(actions, take, Some(finish));
                }
                Decision::Scry {
                    looked,
                    top,
                    bottom,
                    ..
                } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    return self.scry(node, actions, looked, top, bottom);
                }
                Decision::ManifestDread { looked, .. } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::ManifestDread);
                    self.inspected_cards(node, looked)?;
                    // The offer manifests its focus and mills the other inspected card.
                    let mut outcome = vec![EventWord::EntersFaceDown.word()];
                    outcome.extend(program(&ZoneType::Graveyard)?);
                    return self.select_cards(actions, outcome, None);
                }
                Decision::Surveil {
                    looked, graveyard, ..
                } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Surveil);
                    self.inspected_cards(node, looked)?;
                    for &object in graveyard {
                        let card = self.card(object)?;
                        self.edge(node, card, answer(AnswerLabel::Selected));
                    }
                    return self.select_cards(
                        actions,
                        program(&ZoneType::Graveyard)?,
                        Some(literal(
                            Some(TextTerm::Decline.word()),
                            program(&LibraryEnd::Top)?,
                        )),
                    );
                }
                Decision::OrderLibrary {
                    object_ids,
                    next,
                    end,
                    ..
                } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Order);
                    self.ask_text = program(end)?;
                    for (rank, &object) in object_ids[..*next].iter().enumerate() {
                        // Bottom-order offers omit cards already placed in the
                        // draft. The chooser inspected those same exact cards.
                        let card = self.live_card(object, Some(ZoneType::Library));
                        self.edge(node, card, answer(AnswerLabel::Order)).slot = rank;
                    }
                    return self.select_cards(actions, Program::new(), None);
                }
                Decision::Discard {
                    remaining,
                    selected,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Discard);
                    self.remaining = Some(*remaining as i32);
                    for &object in selected {
                        let card = self.card(object)?;
                        self.context.push((answer(AnswerLabel::Selected), card));
                    }
                    return self.select_cards(actions, Program::new(), None);
                }
                Decision::DiscardFromRevealedHand {
                    owner,
                    predicate,
                    optional,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Discard);
                    self.ask_text = program(&(1, ZoneType::Hand, predicate))?;
                    let owner = self.target(Target::Player(*owner));
                    self.context.push((answer(AnswerLabel::From), owner));
                    return self.select_cards(
                        actions,
                        Program::new(),
                        optional.then(|| literal(Some(TextTerm::Decline.word()), Vec::new())),
                    );
                }
                Decision::OpponentSplitsRevealed {
                    owner,
                    revealed,
                    chosen,
                    remaining,
                    effects,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Revealed);
                    self.remaining = Some(*remaining as i32);
                    let owner = self.target(Target::Player(*owner));
                    self.context.push((answer(AnswerLabel::From), owner));
                    for &object in revealed {
                        let card = self.card(object)?;
                        let role = if chosen.contains(&object) {
                            answer(AnswerLabel::Selected)
                        } else {
                            answer(AnswerLabel::From)
                        };
                        self.context.push((role, card));
                    }
                    return self.select_cards(actions, effect_program(effects)?, None);
                }
                Decision::LegendRule { keep, .. } => {
                    self.ask_term = Some(AskTerm::LegendRule);
                    for &object in keep {
                        let legend = self.card(object)?;
                        self.context.push((answer(AnswerLabel::Selected), legend));
                    }
                    return self.select_cards(actions, Program::new(), None);
                }
                Decision::Learn { player } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    return self.learn(actions, *player);
                }
                Decision::ChooseObject {
                    player,
                    effect,
                    optional,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::ObjectSelectorChosen);
                    self.ask_text = effect_program(std::slice::from_ref(effect.as_ref()))?;
                    let controller = self.target(Target::Player(*player));
                    self.context.push((answer(AnswerLabel::From), controller));
                    return self.select_cards(
                        actions,
                        self.ask_text.clone(),
                        optional.then(|| literal(Some(TextTerm::Decline.word()), Vec::new())),
                    );
                }
                Decision::DistributeCounters {
                    kind,
                    remaining,
                    allocations,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::AddCounters);
                    self.ask_text = program(kind)?;
                    self.remaining = Some(*remaining as i32);
                    for &(object, amount) in allocations {
                        let card = self.card(object)?;
                        for _ in 0..amount {
                            self.context.push((answer(AnswerLabel::Selected), card));
                        }
                    }
                    return self.select_cards(actions, program(&(kind, 1))?, None);
                }
                Decision::ExileLinked {
                    owner,
                    zone,
                    predicate,
                    up_to,
                    until,
                    terms,
                    grantee,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::ExileLinked);
                    self.ask_text = program(&(zone, predicate, up_to, until, terms))?;
                    for (role, player) in [
                        (answer(AnswerLabel::Owner), owner),
                        (answer(AnswerLabel::Grantee), grantee),
                    ] {
                        let node = self.target(Target::Player(*player));
                        self.context.push((role, node));
                    }
                    return self.select_cards(
                        actions,
                        Program::new(),
                        up_to.then(|| literal(Some(TextTerm::Decline.word()), Vec::new())),
                    );
                }
                Decision::Payment(payment) | Decision::Behold(payment) => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.cost_objects(node, &payment.receipt)?;
                    return self.resolution_payment(payment, actions);
                }
                Decision::ChoosePaymentX {
                    kind,
                    if_paid,
                    if_declined,
                    ..
                } => {
                    let unit = kind.unit();
                    match kind {
                        PaymentXKind::Mana => {}
                        PaymentXKind::Repeat(unit) => self.ask_text = pips(unit)?,
                        PaymentXKind::CollectEvidence => {
                            self.ask_text = program(&PaymentCost::CollectEvidenceX)?
                        }
                    }
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::X);
                    let paid = literal(Some(TextTerm::PayCost.word()), effect_program(if_paid)?);
                    return self.offers(actions, |_, action| match action {
                        Action::ChooseMode { mode, .. } => {
                            let mut text = program(mode)?;
                            if let Some(unit) = unit {
                                let cost = payment_x_cost(Some(unit), *mode)
                                    .ok_or_else(|| unsupported(action))?;
                                append_term(&mut text, pips(&cost)?);
                            }
                            append_term(&mut text, paid.clone());
                            Ok((text, None))
                        }
                        Action::Decline { .. } => {
                            let effects = if if_declined.is_empty() {
                                Vec::new()
                            } else {
                                effect_program(if_declined)?
                            };
                            Ok((literal(Some(TextTerm::Decline.word()), effects), None))
                        }
                        _ => Err(unsupported(action)),
                    });
                }
                Decision::AssignCombatDamage { pass, assigned, .. } => {
                    return self.combat_damage(*pass, assigned, actions);
                }
                Decision::AllocateRedirection(allocation) => {
                    return self.redirection_allocation(&suspended.execution, allocation, actions);
                }
                Decision::OrderReplacement { candidates, .. } => {
                    return self.replacement_order(&suspended.execution, candidates, actions);
                }
                Decision::EnterAsCopy {
                    replacement_index, ..
                } => {
                    return self.entry_copy(&suspended.execution, *replacement_index, actions);
                }
                Decision::EnterAttacking { .. } => {
                    return self.entry_attack(&suspended.execution, actions);
                }
                Decision::OrderEntryChoices { questions, .. } => {
                    return self.entry_order(&suspended.execution, questions, actions);
                }
                Decision::ChooseEntryValue {
                    question, scope, ..
                } => {
                    if suspended.execution.batch.is_some() {
                        self.event_prompt(&suspended.execution)?;
                    } else {
                        self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    }
                    return self.entry_value(question.kind.clone(), *scope, actions);
                }
                Decision::NameCard { .. } => {
                    return self.name_card(&suspended.execution, &suspended.decision, actions);
                }
                Decision::SearchNamed {
                    owner,
                    name,
                    remaining,
                    any_number,
                    ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Library);
                    self.ask_text = program(&(remaining, any_number))?;
                    if let Some(name) = name {
                        self.ask_text
                            .push(name_word(name, &default_content_pack().name_candidates()));
                    }
                    let owner = self.target(Target::Player(*owner));
                    self.context.push((answer(AnswerLabel::Owner), owner));
                    return self.select_cards(
                        actions,
                        program(&ZoneType::Exile)?,
                        Some(literal(Some(TextTerm::Decline.word()), Vec::new())),
                    );
                }
                Decision::ManaUpfront { .. } => return self.mana_upfront(suspended, actions),
                Decision::ManaChoice { .. } => return self.mana_choice(suspended, actions),
                Decision::ManaSpend {
                    player,
                    cost,
                    completion,
                    ..
                } => {
                    self.ask_term = Some(AskTerm::Mana);
                    self.ask_text = pips(cost)?;
                    self.mana_balance(*player, cost)?;
                    match completion.as_ref() {
                        SpendCompletion::Announced(payment) => {
                            self.payment_subject(*player, payment)?;
                        }
                        SpendCompletion::Upfront(upfront) => {
                            let Decision::ManaUpfront {
                                permanent,
                                activation,
                                resume,
                                ..
                            } = upfront.as_ref()
                            else {
                                unreachable!("expected a mana activation fee");
                            };
                            self.upfront_subject(*player, *permanent, activation)?;
                            self.interrupted_payment(*player, suspended, resume.as_deref())?;
                        }
                        SpendCompletion::Resolution(payment) => {
                            let node =
                                self.resolving_choice(&suspended.execution, &suspended.decision)?;
                            self.cost_objects(node, &payment.receipt)?;
                        }
                        SpendCompletion::Foretell(card)
                        | SpendCompletion::Suspend(card)
                        | SpendCompletion::Plot(card) => {
                            let subject = self.card(game.state.object_of(*card))?;
                            self.ask_on(subject);
                        }
                    }
                    let choices = game.mana_spend_choices(*player, cost);
                    return self.offers(actions, |view, a| {
                        let Action::ChooseMode {
                            mode,
                            player: payer,
                        } = a
                        else {
                            return Err(unsupported(a));
                        };
                        let choice = choices
                            .get(*mode)
                            .filter(|_| payer == player)
                            .ok_or_else(|| unsupported(a))?;
                        let source = game.mana_spend_origin(*player, choice).and_then(|origin| {
                            view.mana_producer(origin.object, answer(AnswerLabel::Context))
                        });
                        Ok((program(&choice.unit)?, source))
                    });
                }
                Decision::CastDuringResolution { offer, .. } => {
                    return self.cast_during_resolution(suspended, offer, actions);
                }
                Decision::PartitionPiles {
                    looked,
                    face_up,
                    next,
                    public,
                    ..
                } => {
                    self.ask_term = Some(AskTerm::PartitionPiles);
                    let holder = self.card(looked[*next])?;
                    self.ask_on(holder);
                    let roles = if *public {
                        [Some(TextTerm::First.word()), Some(TextTerm::Second.word())]
                    } else {
                        [
                            Some(TextTerm::FaceUp.word()),
                            Some(TextTerm::FaceDown.word()),
                        ]
                    };
                    return self.offers(actions, |view, a| {
                        let Action::ChooseMode { mode, .. } = a else {
                            return Err(unsupported(a));
                        };
                        let focus = pile_members(&looked[..*next], face_up, *mode)
                            .map(|id| view.card(id))
                            .collect::<Result<Vec<_>, _>>()?;
                        let pile = view.pile(roles[*mode], &focus, focus.len());
                        Ok((Vec::new(), Some(pile)))
                    });
                }
                Decision::ChoosePile {
                    looked,
                    face_up,
                    owner,
                    public,
                    outcome,
                    ..
                } => {
                    self.ask_term = Some(AskTerm::ChoosePile);
                    let entitled = *public || self.view.shares(*owner);
                    let turning = matches!(outcome, PileOutcome::ExileTurnFaceUp);
                    let roles = if *public || turning {
                        [Some(TextTerm::First.word()), Some(TextTerm::Second.word())]
                    } else {
                        [
                            Some(TextTerm::FaceUp.word()),
                            Some(TextTerm::FaceDown.word()),
                        ]
                    };
                    return self.offers(actions, |view, a| {
                        let Action::ChooseMode { mode, .. } = a else {
                            return Err(unsupported(a));
                        };
                        let count = if *mode == 0 {
                            face_up.len()
                        } else {
                            looked.len() - face_up.len()
                        };
                        let focus = if *mode == 0 && (entitled || !turning) {
                            face_up
                                .iter()
                                .map(|id| view.card(*id))
                                .collect::<Result<_, _>>()?
                        } else if entitled {
                            pile_members(looked, face_up, *mode)
                                .map(|id| view.card(id))
                                .collect::<Result<_, _>>()?
                        } else {
                            vec![]
                        };
                        let pile = view.pile(roles[*mode], &focus, count);
                        Ok((Vec::new(), Some(pile)))
                    });
                }
                Decision::EachPlayerMay {
                    effects, accepting, ..
                } => {
                    let holder =
                        self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_text = effect_program(effects)?;
                    for &seat in accepting {
                        let target = self.target(Target::Player(seat));
                        self.edge(holder, target, answer(AnswerLabel::Accepting));
                    }
                    return self.offers(actions, |_, action| match action {
                        Action::ChooseMode { mode: 0, .. } => Ok((Vec::new(), None)),
                        Action::Decline { .. } => {
                            Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
                        }
                        _ => Err(unsupported(action)),
                    });
                }
                Decision::AttachOnEntry { aura, .. } => {
                    let holder = self
                        .replacement_object(*aura)
                        .unwrap_or_else(|| self.reference_node(*aura, Default::default()));
                    self.ask_on(holder);
                    self.ask_term = Some(AskTerm::AttachedTo);
                    return self.target_offers(actions);
                }
                Decision::Proliferate { chosen, .. } => {
                    let holder =
                        self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Proliferate);
                    for &target in chosen {
                        let target = self.target(target);
                        self.edge(holder, target, answer(AnswerLabel::Chosen));
                    }
                    return self.target_offers(actions);
                }
                Decision::ChooseConniver {
                    candidates, count, ..
                } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    if *count != 1 {
                        self.ask_text = program(count)?;
                    }
                    self.ask_term = Some(AskTerm::Order);
                    return self.offers(actions, |projection, action| {
                        let Action::ChooseMode { mode, .. } = action else {
                            return Err(unsupported(action));
                        };
                        let object = candidates[*mode];
                        let node = projection.replacement_object(object).unwrap_or_else(|| {
                            projection.reference_node(object, projection.view.reference(object))
                        });
                        Ok((Vec::new(), Some(node)))
                    });
                }
                Decision::OrderMeldedCards { cards, .. } => {
                    self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Order);
                    return self.offers(actions, |view, action| {
                        let Action::ChooseMode { mode, .. } = action else {
                            return Err(unsupported(action));
                        };
                        let object = game.state.object_of(cards[*mode]);
                        let node = view
                            .replacement_object(object)
                            .unwrap_or_else(|| view.reference_node(object, Default::default()));
                        Ok((Vec::new(), Some(node)))
                    });
                }
                Decision::OrderGraveyard {
                    object_ids, next, ..
                } => {
                    let node = self.resolving_choice(&suspended.execution, &suspended.decision)?;
                    self.ask_term = Some(AskTerm::Order);
                    for (rank, &id) in object_ids[..*next].iter().enumerate() {
                        let card = self.card(id)?;
                        self.edge(node, card, answer(AnswerLabel::Order)).slot = rank;
                    }
                    return self.select_cards(actions, Program::new(), None);
                }
                Decision::OrderSpellCopies {
                    spell,
                    recipients,
                    next,
                    ..
                } => {
                    let holder = self.target(*spell);
                    self.ask_on(holder);
                    self.ask_term = Some(AskTerm::Order);
                    for (rank, &id) in recipients[..*next].iter().enumerate() {
                        let target = self.card(id)?;
                        self.edge(holder, target, answer(AnswerLabel::Order)).slot = rank;
                    }
                    return self.select_cards(actions, vec![], None);
                }
            }
        }
        match (
            game.pending_choice.as_ref(),
            game.state.trigger_placement.as_deref(),
        ) {
            (
                Some(PendingChoice::AnnounceAdditionalCount {
                    player,
                    object,
                    cast,
                    slot,
                }),
                _,
            ) => {
                self.announce(*object)?;
                self.ask_term = Some(AskTerm::AdditionalCosts);
                self.ask_text =
                    program(&[&cast.spell(&game.state[*object]).additional_costs[*slot]])?;
                self.offers(actions, |_, action| {
                    let Action::ChooseMode { mode, .. } = action else {
                        return Err(unsupported(action));
                    };
                    let choice = game.with_additional_count(*object, cast, *slot, *mode as u8);
                    let price = game
                        .effective_spell_cost(*player, *object, &choice, None)
                        .ok_or_else(|| unsupported(action))?;
                    let mut text = program(mode)?;
                    text.extend(pips(&price)?);
                    Ok((text, None))
                })
            }
            (Some(PendingChoice::TurnFaceUpX { object, .. }), _) => {
                let node = self.card(*object)?;
                self.ask_on(node);
                self.announce_x(actions)
            }
            (Some(PendingChoice::AnnounceX { object, .. }), _) => {
                self.announce(*object)?;
                self.announce_x(actions)
            }
            (
                Some(PendingChoice::ActivationX {
                    player,
                    source,
                    ability,
                    ..
                }),
                _,
            ) => {
                let text = self.activation_program(*source, ability, None)?;
                self.announce_activation(*player, *source, text, 0);
                self.announce_x(actions)
            }
            (
                Some(PendingChoice::FreeCastChoice {
                    player,
                    object,
                    cast,
                }),
                _,
            ) => {
                self.announce(*object)?;
                self.ask_term = Some(AskTerm::AdditionalCosts);
                let price = |choice| {
                    game.cast_price_after_choices(
                        *player,
                        *object,
                        choice,
                        CastChoiceStep::Alternative(0),
                    )
                    .as_ref()
                    .map(pips)
                    .transpose()
                    .map(Option::unwrap_or_default)
                };
                let paid = price(cast.clone())?;
                self.ask_text = paid.clone();
                self.offers(actions, |_, action| {
                    let (role, mana) = match action {
                        Action::PayCost { .. } => (
                            TextTerm::PayCost,
                            price(
                                cast.clone()
                                    .without_mana_cost()
                                    .ok_or_else(|| unsupported(action))?,
                            )?,
                        ),
                        Action::Decline { .. } => (TextTerm::Decline, paid.clone()),
                        _ => return Err(unsupported(action)),
                    };
                    Ok((literal(Some(role.word()), mana), None))
                })
            }
            (
                Some(PendingChoice::CastCostChoice {
                    player,
                    object,
                    cast,
                    step,
                }),
                _,
            ) => {
                self.announce(*object)?;
                let prompt = game
                    .cast_cost_prompt(*player, *object, cast, *step)
                    .ok_or_else(|| PolicyInputError::projection("missing optional cost"))?;
                self.ask_term = Some(match prompt {
                    CastCostPrompt::Alternative(_, _) => AskTerm::AlternativeCosts,
                    CastCostPrompt::Additional(_, _, _)
                    | CastCostPrompt::Casualty(_, _)
                    | CastCostPrompt::Conspire(_, _) => AskTerm::AdditionalCosts,
                });
                self.ask_text = match &prompt {
                    CastCostPrompt::Alternative(_, cost) => program(&[cost])?,
                    CastCostPrompt::Additional(_, _, cost) => program(&[cost])?,
                    CastCostPrompt::Casualty(_, instance) => {
                        let card = self.card(instance.grant.source)?;
                        self.context.push((answer(AnswerLabel::From), card));
                        program(&[crate::state::ability::PaymentCost::Sacrifice(
                            instance.cost(),
                        )])?
                    }
                    CastCostPrompt::Conspire(_, grant) => {
                        let card = self.card(grant.source)?;
                        self.context.push((answer(AnswerLabel::From), card));
                        program(&Toward::Conspire)?
                    }
                };
                self.offers(actions, |_, action| {
                    let pay = match action {
                        Action::PayCost { .. } => true,
                        Action::Decline { .. } => false,
                        _ => return Err(unsupported(action)),
                    };
                    let role = Some(if pay {
                        TextTerm::PayCost.word()
                    } else {
                        TextTerm::Decline.word()
                    });
                    let (choice, next) =
                        prompt.answer(cast, pay).map_err(|_| unsupported(action))?;
                    let cost = game.cast_price_after_choices(*player, *object, choice, next);
                    let mana = cost.as_ref().map(pips).transpose()?.unwrap_or_default();
                    Ok((literal(role, mana), None))
                })
            }
            (Some(PendingChoice::Splice { object, cast, .. }), _) => {
                self.ask_term = Some(AskTerm::AdditionalCosts);
                let holder = self.announce(*object)?;
                for (_, card) in cast.announced_costs.spliced() {
                    let target = self.card(
                        card.ok_or_else(|| PolicyInputError::projection("missing splice card"))?,
                    )?;
                    self.edge(holder, target, answer(AnswerLabel::Chosen));
                }
                self.offers(actions, |view, action| match action {
                    Action::SelectCard { object, .. } => {
                        let (_, cost) = game
                            .splice_ability(*object)
                            .ok_or_else(|| unsupported(action))?;
                        Ok((
                            literal(
                                Some(TextTerm::Revealed.word()),
                                match cost {
                                    PaymentCost::Mana(mana) => pips(mana)?,
                                    _ => program(cost)?,
                                },
                            ),
                            Some(view.card(*object)?),
                        ))
                    }
                    Action::Decline { .. } => {
                        Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
                    }
                    _ => Err(unsupported(action)),
                })
            }
            (Some(PendingChoice::HarmonizeTap { object, .. }), _)
            | (Some(PendingChoice::EmergeSacrifice { object, .. }), _) => {
                let (toward, chosen) = if matches!(
                    game.pending_choice,
                    Some(PendingChoice::EmergeSacrifice { .. })
                ) {
                    (Toward::Emerge, TextTerm::Sacrifice)
                } else {
                    (Toward::Harmonize, TextTerm::Tap)
                };
                self.ask_term = Some(AskTerm::AdditionalCosts);
                self.ask_text = program(&toward)?;
                self.announce(*object)?;
                self.offers(actions, |view, action| match action {
                    Action::SelectCard { object, .. } => {
                        Ok((vec![chosen.word()], Some(view.card(*object)?)))
                    }
                    Action::Decline { .. } => {
                        Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
                    }
                    _ => Err(unsupported(action)),
                })
            }
            (Some(PendingChoice::AdditionalCost { object, cast, .. }), _) => {
                self.ask_term = Some(AskTerm::AdditionalCosts);
                self.announce(*object)?;
                let branches = game.spell_cost_branches(*object, cast);
                self.offers(actions, |_, action| {
                    let Action::ChooseMode { mode, .. } = action else {
                        return Err(unsupported(action));
                    };
                    let branch = branches.get(*mode).ok_or_else(|| unsupported(action))?;
                    Ok((
                        literal(Some(TextTerm::PayCost.word()), program(branch)?),
                        None,
                    ))
                })
            }
            (
                Some(PendingChoice::AnnounceHybrid {
                    player,
                    object,
                    cast,
                }),
                _,
            ) => {
                self.ask_term = Some(AskTerm::Hybrid);
                self.announce(*object)?;
                let options = game
                    .hybrid_options(*player, *object, cast)
                    .expect("hybrid announcement");
                self.ask_text = program(&options)?;
                self.offers(actions, |_, action| {
                    let Action::ChooseMode { mode, .. } = action else {
                        return Err(unsupported(action));
                    };
                    let option = options.get(*mode).ok_or_else(|| unsupported(action))?;
                    Ok((
                        literal(Some(TextTerm::PayCost.word()), program(option)?),
                        None,
                    ))
                })
            }
            (
                Some(PendingChoice::ActivationHybrid {
                    player,
                    source,
                    ability,
                    x,
                    hybrid,
                    ..
                }),
                _,
            ) => {
                self.ask_term = Some(AskTerm::Hybrid);
                let text = self.activation_program(*source, ability, None)?;
                self.announce_activation(*player, *source, text, *x);
                let options = crate::flow::game::Game::activation_hybrid_options(ability, *hybrid)
                    .expect("hybrid announcement");
                self.ask_text = program(&options)?;
                self.offers(actions, |_, action| {
                    let Action::ChooseMode { mode, .. } = action else {
                        return Err(unsupported(action));
                    };
                    let option = options.get(*mode).ok_or_else(|| unsupported(action))?;
                    Ok((
                        literal(Some(TextTerm::PayCost.word()), program(option)?),
                        None,
                    ))
                })
            }
            (
                Some(PendingChoice::ActivationUnattach {
                    player,
                    source,
                    ability,
                    x,
                    bound,
                    ..
                }),
                _,
            ) => {
                self.ask_term = Some(AskTerm::Unattach);
                let text = if bound.mode_count() == 0 {
                    self.activation_program(*source, ability, None)?
                } else {
                    program(&bound.displayed())?
                };
                self.announce_activation(*player, *source, text, *x);
                self.offers(actions, |view, action| {
                    let Action::SelectCard { object, .. } = action else {
                        return Err(unsupported(action));
                    };
                    Ok((literal(None, Vec::new()), Some(view.card(*object)?)))
                })
            }
            (Some(PendingChoice::Pay { player, payment }), _) => {
                let (power, toward, selected) = match &payment.owed[0] {
                    CostComponent::Mana { .. } | CostComponent::TapPays { .. } => {
                        return self.announced_mana_payment(*player, payment, actions);
                    }
                    CostComponent::Sacrifice(cost, toward)
                    | CostComponent::ReturnToHand(cost, toward) => {
                        let toward = *toward;
                        let (term, action) =
                            if matches!(payment.owed[0], CostComponent::Sacrifice(..)) {
                                (AskTerm::Sacrifice, TextTerm::Sacrifice)
                            } else {
                                (AskTerm::ReturnToHand, TextTerm::ReturnToHand)
                            };
                        self.ask_term = Some(term);
                        self.ask_text = program(&(&cost.predicate, cost.another, toward))?;
                        self.remaining =
                            payment.reserved_remaining().map(|(_, count)| count as i32);
                        self.payment_subject(*player, payment)?;
                        let take = literal(Some(action.word()), pips(payment.mana().0)?);
                        return self.select_cards(actions, take, None);
                    }
                    CostComponent::Tap(cost, toward) => {
                        self.payment_subject(*player, payment)?;
                        return self.tap_cost(actions, &cost.predicate, cost.count, *toward);
                    }
                    component @ (CostComponent::Discard | CostComponent::DiscardMatching(_)) => {
                        self.ask_term = Some(AskTerm::Discard);
                        let predicate = match component {
                            CostComponent::DiscardMatching(predicate) => Some(predicate.as_ref()),
                            _ => None,
                        };
                        self.ask_text = program(&(1, ZoneType::Hand, predicate))?;
                        self.payment_subject(*player, payment)?;
                        return self.select_cards(actions, Program::new(), None);
                    }
                    CostComponent::Behold {
                        predicate,
                        remaining,
                        exile,
                        ..
                    } => {
                        self.ask_term = Some(AskTerm::Behold);
                        self.ask_text = program(predicate)?;
                        // Distinct picks still owed (CR 701.4a), when several.
                        if *remaining > 1 {
                            self.ask_text.extend(program(&u64::from(*remaining))?);
                        }
                        self.ask_text.extend(pips(payment.mana().0)?);
                        self.payment_subject(*player, payment)?;
                        return self.offers(actions, |view, action| {
                            let Action::SelectCard { object, .. } = action else {
                                return Err(unsupported(action));
                            };
                            // An exiled pick is linked to the permanent, not
                            // revealed (CR 607.2a).
                            let role = if *exile {
                                Some(AskTerm::ExileLinked.word())
                            } else if game.state.zones.zone_of(*object) == Some(ZoneType::Hand) {
                                Some(TextTerm::Revealed.word())
                            } else {
                                None
                            };
                            Ok((literal(role, Vec::new()), Some(view.card(*object)?)))
                        });
                    }
                    CostComponent::Blight(count) => {
                        self.ask_term = Some(AskTerm::Blight);
                        self.ask_text = program(&(*count as u64))?;
                        self.ask_text.extend(pips(payment.mana().0)?);
                        self.payment_subject(*player, payment)?;
                        return self.offers(actions, |view, action| {
                            let Action::SelectCard { object, .. } = action else {
                                return Err(unsupported(action));
                            };
                            Ok((literal(None, Vec::new()), Some(view.card(*object)?)))
                        });
                    }
                    CostComponent::TapPower {
                        power,
                        toward,
                        selected,
                    } => (power, toward, selected),
                    component @ (CostComponent::AnyOf(_)
                    | CostComponent::BeholdChosenType { .. }
                    | CostComponent::Choose(_)
                    | CostComponent::Exile { .. }
                    | CostComponent::Reveal(_)
                    | CostComponent::ExileFromHand { .. }
                    | CostComponent::Forage { .. }
                    | CostComponent::ExileFromGraveyard { .. }
                    | CostComponent::ExileFromGraveyardSymbols { .. }
                    | CostComponent::CollectEvidence { .. }
                    | CostComponent::ExileFromGraveyardCardTypes { .. }
                    | CostComponent::Craft { .. }
                    | CostComponent::Unattach(_)
                    | CostComponent::SacrificePower { .. }
                    | CostComponent::ExileTotalManaValue { .. }
                    | CostComponent::RemoveCounters { .. }) => {
                        self.payment_subject(*player, payment)?;
                        return self.component_offers(component, actions);
                    }
                    CostComponent::Life(_)
                    | CostComponent::LifeForMana(_)
                    | CostComponent::OpponentGainsLife(_)
                    | CostComponent::RemoveSourceCounters(..)
                    | CostComponent::AddCounters(..)
                    | CostComponent::RemovePlayerCounters(..)
                    | CostComponent::GetCounters(..)
                    | CostComponent::DiscardAtRandom
                    | CostComponent::DiscardHand
                    | CostComponent::RevealChosen
                    | CostComponent::Loyalty(_)
                    | CostComponent::Source(_)
                    | CostComponent::Grantor(..) => {
                        return Err(PolicyInputError::projection(
                            "automatic cost published a decision",
                        ));
                    }
                };
                self.ask_term = match toward {
                    Toward::Crew | Toward::Saddle | Toward::Teamwork => Some(AskTerm::TapPower),
                    _ => return Err(PolicyInputError::projection("unknown tap-for-power cost")),
                };
                self.ask_text = program(toward)?;
                self.remaining = i32::try_from(*power).ok();
                let ability = self.payment_subject(*player, payment)?;
                for &object in selected {
                    self.object_edge(ability, object, answer(AnswerLabel::Selected));
                }
                self.offers(actions, |view, action| match action {
                    Action::SelectCard { object, .. } => {
                        Ok((vec![TextTerm::Tap.word()], Some(view.card(*object)?)))
                    }
                    Action::PayCost { .. } => {
                        Ok((literal(Some(TextTerm::Decline.word()), Vec::new()), None))
                    }
                    _ => Err(unsupported(action)),
                })
            }
            (Some(PendingChoice::ActivationMode(t)), _) => {
                let effects = self.activation_effects(t.source, &t.ability);
                let node =
                    self.announce_activation(t.player, t.source, program(effects.as_ref())?, t.x);
                for mode in t.bound.modes() {
                    self.nodes[node].programs.push(vec![
                        TextTerm::ChosenMode.word(),
                        (TokenKind::Integer as u16, mode as i32),
                    ]);
                }
                let rule = t.ability.effects.modes().expect("announced modes");
                self.modes(actions, &rule.modes, &rule.costs, None, &[])
            }
            (
                Some(PendingChoice::SpellMode {
                    object,
                    cast,
                    chosen_modes,
                    ..
                }),
                _,
            ) => {
                let face = cast.spell(&game.state[*object]);
                let node = self.announce(*object)?;
                for &mode in chosen_modes {
                    self.nodes[node].programs.push(vec![
                        TextTerm::ChosenMode.word(),
                        (TokenKind::Integer as u16, mode as i32),
                    ]);
                }
                let rule = face.spell_modes().expect("announced modes");
                self.remaining = rule.remaining_pawprints(chosen_modes).map(i32::from);
                self.modes(
                    actions,
                    &rule.modes,
                    &rule.costs,
                    rule.escalate
                        .as_deref()
                        .filter(|_| !chosen_modes.is_empty()),
                    &rule.pawprints,
                )
            }
            (Some(PendingChoice::ChooseTargets { targeting: t, .. }), _) => {
                let text = self.spell_targeting(t)?;
                self.choose_target(actions, &text, t.targets.cursor)
            }
            (Some(PendingChoice::ActivatedTarget(t)), _) => {
                let effects = self.activation_effects(t.source, &t.ability);
                let text = self.activation_targeting(t, &effects)?;
                self.choose_target(actions, &text, t.targets.cursor)
            }
            (
                Some(PendingChoice::DivideAmount {
                    slots,
                    next,
                    remaining,
                    parent,
                    ..
                }),
                _,
            ) => {
                let effects;
                let (text, requirement) = match parent.as_ref() {
                    DivisionParent::Spell(t) => (self.spell_targeting(t)?, t.targets.cursor),
                    DivisionParent::Activation(t) => {
                        effects = self.activation_effects(t.source, &t.ability);
                        (self.activation_targeting(t, &effects)?, t.targets.cursor)
                    }
                    DivisionParent::Trigger { targets, .. } => (
                        self.trigger_targeting(&targets.answers.divisions)?,
                        targets.cursor,
                    ),
                };
                self.divide_targets(
                    actions,
                    &text,
                    requirement,
                    parent.chosen()[slots[*next]],
                    *remaining,
                )
            }
            (None, Some(placement)) => self.trigger_placement(placement, kind, actions),
            (None, None)
                if matches!(
                    kind,
                    ActionSpaceKind::DeclareAttacker | ActionSpaceKind::DeclareBlocker
                ) =>
            {
                let Some((_, _, creature)) = game.action_space().and_then(|space| space.declarer())
                else {
                    return Err(PolicyInputError::projection(
                        "combat prompt has no declarer",
                    ));
                };
                let creature = self.target(Target::Permanent(creature));
                self.ask_on(creature);
                self.ask_term = if kind == ActionSpaceKind::DeclareAttacker {
                    Some(AskTerm::Attackers)
                } else {
                    Some(AskTerm::Blockers)
                };
                self.offers(actions, |view, a| {
                    let (role, target) = match a {
                        Action::DeclareAttacker {
                            attack: Some(AttackTarget::Player(seat)),
                            exert,
                            ..
                        } => (
                            exert.then(|| TextTerm::Exert.word()),
                            Some(view.target(Target::Player(*seat))),
                        ),
                        Action::DeclareAttacker {
                            attack: Some(AttackTarget::Permanent(object)),
                            exert,
                            ..
                        } => (
                            exert.then(|| TextTerm::Exert.word()),
                            Some(view.card(*object)?),
                        ),
                        Action::DeclareBlocker {
                            attacker: Some(id), ..
                        } => (None, Some(view.target(Target::Permanent(*id)))),
                        Action::DeclareAttacker { attack: None, .. }
                        | Action::DeclareBlocker { attacker: None, .. } => {
                            (Some(TextTerm::Decline.word()), None)
                        }
                        _ => return Err(unsupported(a)),
                    };
                    Ok((literal(role, Vec::new()), target))
                })
            }
            (None, None) if kind == ActionSpaceKind::Priority => {
                self.ask_term = Some(AskTerm::Priority);
                if let Some(item) = game.state.stack_objects.last() {
                    self.context
                        .push((answer(AnswerLabel::Target), self.targets[&item.as_target()]));
                }
                self.offers(actions, |view, a| match a {
                    Action::PassPriority { .. } => Ok((
                        literal(Some(TextTerm::PassPriority.word()), Vec::new()),
                        None,
                    )),
                    Action::TurnFaceUp { object, .. } => {
                        // Where two rules allow it, the first (morph) is shown.
                        let payment = match game.turn_up_mana_costs(*object).next() {
                            Some(cost) => pips(&cost)?,
                            None if game.state.zones.zone_of(*object) == Some(crate::state::zone::ZoneType::Command) => Vec::new(),
                            None => return Err(unsupported(a)),
                        };
                        Ok((
                            literal(Some(TextTerm::TurnFaceUp.word()), payment),
                            Some(view.card(*object)?),
                        ))
                    }
                    Action::UnlockDoor { object, door, .. } => {
                        let cost = game
                            .locked_door_cost(*object, *door)
                            .ok_or_else(|| unsupported(a))?;
                        let mut program = vec![super::designation_term(door.designation()).word()];
                        program.extend(pips(&cost)?);
                        Ok((
                            literal(Some(TextTerm::UnlockDoor.word()), program),
                            Some(view.card(*object)?),
                        ))
                    }
                    Action::Plot {
                        player,
                        object,
                        granted,
                    } => {
                        let cost = game
                            .plot_cost(*player, *object, *granted)
                            .ok_or_else(|| unsupported(a))?;
                        Ok((literal(Some(TextTerm::Plot.word()), pips(&cost)?), Some(view.card(*object)?)))
                    }
                    Action::Suspend { object, .. } => {
                        let (_, cost) = game
                            .state
                            .card_of(*object)
                            .and_then(|_| game.state[*object].suspend())
                            .ok_or_else(|| unsupported(a))?;
                        Ok((
                            literal(Some(TextTerm::Suspend.word()), pips(cost)?),
                            Some(view.card(*object)?),
                        ))
                    }
                    Action::TakeCompanion { object, .. } => Ok((
                        literal(
                            Some(TextTerm::Companion.word()),
                            pips(&ManaCost::parse("3"))?,
                        ),
                        Some(view.card(*object)?),
                    )),
                    Action::Foretell { object, .. } => Ok((
                        literal(
                            Some(TextTerm::Foretell.word()),
                            pips(&ManaCost::parse(FORETELL_ACTION_COST))?,
                        ),
                        Some(view.card(*object)?),
                    )),
                    Action::CastSpell {
                        object,
                        profile,
                        player,
                        ..
                    }
                    | Action::PlayLand {
                        object,
                        profile,
                        player,
                        ..
                    } => {
                        let route = game.resolved_play_route(a);
                        let grant = match route {
                            Some(PlayRoute::Grant(key)) => game.grant_by_key(*object, key),
                            _ => None,
                        };
                        let land = matches!(a, Action::PlayLand { .. });
                        let prepared = grant.is_some_and(|g| g.is_keyword(PlayKeyword::Prepared));
                        let role = if land {
                            TextTerm::PlayLand
                        } else if prepared {
                            TextTerm::Prepared
                        } else {
                            TextTerm::CastSpell
                        };
                        let permission = grant.filter(|_| !prepared).map(|g| (g, *player));
                        let (mut text, focus) =
                            view.play_offer(*object, *profile, Some(role.word()), permission)?;
                        if let Some(price) = (!land)
                            .then(|| game.priority_cast_price(*player, *object, *profile, route, a.flash_cleanup_sacrifice()))
                            .flatten()
                        {
                            let mut terms = price
                                .mana
                                .as_ref()
                                .map(pips)
                                .transpose()?
                                .unwrap_or_default();
                            if price.warped {
                                terms.extend(program(&PlayKeyword::Warp)?);
                            }
                            if let Some(
                                keyword @ (PlayKeyword::Escape
                                | PlayKeyword::Harmonize
                                | PlayKeyword::Blitz),
                            ) = price.keyword
                            {
                                terms.extend(program(&keyword)?);
                            } else if price.leave_stack == LeaveStack::Exile {
                                match route {
                                    Some(PlayRoute::SelfCard(_)) => {
                                        terms.push(TextTerm::PrintedFlashback.word());
                                    }
                                    Some(PlayRoute::Grant(_) | PlayRoute::Static { .. }) => {
                                        terms.push(TextTerm::GrantedFlashback.word());
                                    }
                                    _ => {}
                                }
                            }
                            if !price.additional.is_empty() {
                                terms.extend(program(&price.additional)?);
                            }
                            if let Some(spending) = price.spending {
                                terms.extend(program(&spending)?);
                            }
                            if price.waterbend {
                                terms.push(TextTerm::Waterbend.word());
                            }
                            if !terms.is_empty() {
                                append_term(
                                    &mut text,
                                    literal(Some(TextTerm::PayCost.word()), terms),
                                );
                            }
                            if price.flash_cleanup_sacrifice {
                                append_term(
                                    &mut text,
                                    literal(
                                        Some(TextTerm::Permission.word()),
                                        program(&crate::state::card::StaticAbility::FlashWithCleanupSacrifice)?,
                                    ),
                                );
                            }
                            if price.leave_stack != LeaveStack::Normal {
                                append_term(
                                    &mut text,
                                    literal(
                                        Some(TextTerm::Permission.word()),
                                        program(&price.leave_stack)?,
                                    ),
                                );
                            }
                        }
                        Ok((text, focus))
                    }
                    _ => view.mana_ability_offer(a),
                })
            }
            _ => Err(PolicyInputError::projection("unsupported decision")),
        }
    }
}

#[track_caller]
pub(super) fn unsupported(action: &Action) -> PolicyInputError {
    PolicyInputError::projection(format!("unsupported offer {:?}", action.action_type()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::payment::Help;
    use crate::policy_input::admit_words;
    use crate::state::{card::CardType, mana::SpendingContext};

    #[test]
    fn resolution_cost_projects_counters_any_of_and_clamped_counts() {
        let mut mana = ManaCost::parse("2U");
        mana.purpose = SpendingContext::cast([], [CardType::Instant]);
        let any_of = CostComponent::AnyOf(vec![
            vec![CostComponent::GetCounters(CounterKind::Poison, 2)],
            vec![
                CostComponent::Mana {
                    cost: mana,
                    help: Help::default(),
                },
                CostComponent::Discard,
            ],
        ]);
        let projected = resolution_cost(&any_of).expect("project AnyOf resolution cost");
        let encoded = program(&[projected]).expect("encode AnyOf resolution cost");
        assert!(admit_words(encoded).is_ok());

        let tap_power = resolution_cost(&CostComponent::TapPower {
            power: i64::MAX,
            toward: Toward::Crew,
            selected: Vec::new(),
        })
        .expect("clamp TapPower");
        assert_eq!(
            tap_power,
            PaymentCost::TapPower {
                power: i32::MAX,
                toward: Toward::Crew,
            }
        );

        let remove_source =
            resolution_cost(&CostComponent::RemoveSourceCounters(CounterKind::Time, -5))
                .expect("clamp negative source counters");
        assert_eq!(
            remove_source,
            PaymentCost::RemoveCounters {
                from: ObjectSelector::This,
                kind: Some(CounterKind::Time),
                count: 0,
            }
        );

        let loyalty = resolution_cost(&CostComponent::Loyalty(i32::MIN)).expect("clamp loyalty");
        assert_eq!(loyalty, PaymentCost::Loyalty(LoyaltyCost::Fixed(i16::MIN)));
    }

    #[test]
    fn public_cost_component_strips_internal_mana_fields_inside_any_of() {
        use crate::flow::game::Game;
        use crate::state::player::{GameSetup, PlayerConfig};
        use std::collections::BTreeMap;

        let deck = BTreeMap::from([("Island".to_owned(), 40)]);
        let game = Game::new(
            GameSetup::from(vec![
                PlayerConfig::new("a", deck.clone()),
                PlayerConfig::new("b", deck),
            ]),
            1,
            false,
        );
        let object = game
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))[0];

        let mut mana = ManaCost::parse("3B");
        mana.purpose = SpendingContext::cast([], [CardType::Sorcery]);
        let component = CostComponent::AnyOf(vec![
            vec![CostComponent::Mana {
                cost: mana,
                help: Help {
                    delve: Some(object),
                    ..Help::default()
                },
            }],
            vec![CostComponent::Life(LifePayment::LIFE)],
        ]);
        let raw = program(&component).expect("encode unsanitized component");
        assert!(admit_words(raw).is_err());
        let sanitized = public_cost_component(&component);
        let CostComponent::AnyOf(branches) = &sanitized else {
            panic!("expected AnyOf");
        };
        let CostComponent::Mana { cost, help } = &branches[0][0] else {
            panic!("expected Mana branch");
        };
        assert_eq!(cost.purpose, SpendingContext::default());
        assert_eq!(help.delve, None);
        let cleaned = program(&sanitized).expect("encode sanitized component");
        assert!(admit_words(cleaned).is_ok());
    }
}
