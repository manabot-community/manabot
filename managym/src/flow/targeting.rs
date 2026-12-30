//! Target announcement for spells and abilities (CR 601.2c-d, 602.2b, 603.3d).

use std::collections::BTreeMap;

use serde::ser::SerializeMap;

use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind, AgentError},
    flow::{
        decision::Frame,
        game::{
            ActivatedTargeting, ActivationSource, CastChoices, DivisionParent, Game, PendingChoice,
            SpellTargeting,
        },
        payment::{CostComponent, Operation},
        trigger::PendingTrigger,
    },
    state::{
        ability::{
            BoundClause, EffectValue, ObjectSelector, PaymentCost, TargetChooser, TargetRelation,
            TargetsTogether,
        },
        bound_program::{BoundProgram, ClauseId, ClauseLayout},
        card::EffectiveActivation,
        game_object::{AbilitySource, ObjectId, PlayerId, PublicId, Target},
        payment::{How, PaymentReceipt, Toward},
        stack_object::{AnnouncedCosts, TargetAnswers},
    },
};

/// The clause being announced and the answers so far, with a clause for each
/// target, including clause 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetAnnouncement {
    /// Position in the ordered offer list, including its terminal position.
    pub cursor: usize,
    pub answers: TargetAnswers,
}

impl TargetAnnouncement {
    fn choose(&mut self, bound: &BoundProgram, id: ClauseId, target: Target) {
        if self.answers.chosen.is_empty() {
            self.answers.layout = ClauseLayout::new(bound.segments());
        }
        self.answers.chosen.push(target);
        self.answers.clauses.push(id);
    }

    fn pairs(&self) -> impl Iterator<Item = (ClauseId, Target)> + Clone + '_ {
        self.answers
            .clauses
            .iter()
            .copied()
            .zip(self.answers.chosen.iter().copied())
    }

    fn clause_slots(&self, id: ClauseId) -> impl Iterator<Item = usize> + Clone + '_ {
        self.answers
            .clauses
            .iter()
            .enumerate()
            .filter_map(move |(slot, &clause)| (clause == id).then_some(slot))
    }

    fn clause_targets(&self, id: ClauseId) -> impl Iterator<Item = Target> + Clone + '_ {
        self.clause_slots(id).map(|slot| self.answers.chosen[slot])
    }

    fn current_count(&self, id: ClauseId) -> usize {
        self.clause_slots(id).count()
    }

    /// A target-dependent price is final once the next pick fills the last clause.
    pub(crate) fn next_pick_completes(
        &self,
        bound: &BoundProgram,
        x: i32,
        costs: &AnnouncedCosts,
    ) -> bool {
        let clauses = bound.clauses();
        self.cursor + 1 == clauses.len()
            && clauses
                .last()
                .is_some_and(|clause| self.current_count(clause.id) + 1 >= clause.max_for(x, costs))
    }

    /// A placing trigger's divided clause keeps its pending-choice keys.
    pub(super) fn serialize_trigger<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("requirement", &self.cursor)?;
        map.serialize_entry("chosen", &self.answers.chosen)?;
        if !self.answers.divisions.is_empty() {
            map.serialize_entry("divisions", &self.answers.divisions)?;
        }
        map.end()
    }

    // Keep the v16 pending-choice fields and field order at the digest boundary.
    pub(super) fn serialize_spell<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("requirement_index", &self.cursor)?;
        map.serialize_entry("chosen", &self.answers.chosen)?;
        map.serialize_entry("chosen_req_indices", self.answers.indices().as_slice())?;
        if !self.answers.divisions.is_empty() {
            map.serialize_entry("target_divisions", &self.answers.divisions)?;
        }
        map.end()
    }

    pub(super) fn serialize_activation<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("chosen", &self.answers.chosen)?;
        let clauses = self.answers.activation_indices();
        if !clauses.is_empty() {
            map.serialize_entry("target_req_indices", clauses.as_slice())?;
        }
        if !self.answers.divisions.is_empty() {
            map.serialize_entry("target_divisions", &self.answers.divisions)?;
        }
        if self.cursor != 0 {
            map.serialize_entry("requirement", &self.cursor)?;
        }
        map.end()
    }
}

#[derive(Clone, Copy)]
enum TargetProducer<'a> {
    Spell {
        object: ObjectId,
        cast: &'a CastChoices,
    },
    Activation {
        source: ActivationSource,
        index: usize,
        ability: &'a EffectiveActivation,
    },
    Trigger,
}

#[derive(Clone, Copy)]
struct TargetContext<'a> {
    controller: PlayerId,
    identity: Option<AbilitySource>,
    x: i32,
    /// "That much" for a triggered ability; zero otherwise.
    triggering_amount: i32,
    spent: &'a PaymentReceipt,
    /// Costs the source announced; `TimesKicked` bounds read them (CR 702.33c).
    announced_costs: &'a AnnouncedCosts,
    follows_departure: bool,
    /// The triggering event's object (CR 603.3d), read by `Triggering` bounds.
    trigger_context: Option<Target>,
    triggering_player: Option<PlayerId>,
    producer: TargetProducer<'a>,
    /// The trigger occurrence's remembered subjects (`OtherThanTargeted`).
    remembered: &'a [crate::state::binding::ObjectBinding],
}

impl<'a> TargetContext<'a> {
    fn spell(controller: PlayerId, object: ObjectId, cast: &'a CastChoices) -> Self {
        Self {
            controller,
            identity: Some(AbilitySource::new(object, None)),
            x: i32::from(cast.x),
            triggering_amount: 0,
            spent: PaymentReceipt::none(),
            announced_costs: &cast.announced_costs,
            follows_departure: false,
            trigger_context: None,
            triggering_player: None,
            producer: TargetProducer::Spell { object, cast },
            remembered: &[],
        }
    }

    fn trigger(trigger: &'a PendingTrigger) -> Self {
        Self {
            controller: trigger.controller,
            identity: trigger.source_identity,
            x: trigger.x,
            triggering_amount: trigger.triggering_amount,
            spent: &trigger.spent,
            announced_costs: &trigger.announced_costs,
            follows_departure: trigger.follows_departure,
            trigger_context: trigger.context,
            triggering_player: trigger.player,
            producer: TargetProducer::Trigger,
            remembered: &trigger.remembered,
        }
    }

    fn chooser(self, clause: BoundClause) -> Option<PlayerId> {
        match clause.chooser() {
            TargetChooser::Controller => Some(self.controller),
            TargetChooser::Opponent => Some(PlayerId(1 - self.controller.0)),
            TargetChooser::TriggeringPlayer => self.triggering_player,
        }
    }

    fn minimum(self, clause: BoundClause) -> usize {
        clause.min_for(self.x, self.announced_costs)
    }

    fn can_decline(self, clause: BoundClause, count: usize, max: usize) -> bool {
        let min = self.minimum(clause);
        count >= min && count < max && max > min
    }
}

pub(super) struct TargetOffer<T> {
    chooser: PlayerId,
    legal_targets: T,
    can_decline: bool,
}

pub(super) enum TargetStep<T = Vec<Target>> {
    Offer(TargetOffer<T>),
    Divide { slots: Vec<usize>, total: i32 },
    Impossible,
    Complete,
}

impl TargetOffer<Vec<Target>> {
    pub(super) fn into_action_space(self) -> ActionSpace {
        target_actions(
            self.chooser,
            self.legal_targets,
            self.can_decline,
            Vec::new(),
        )
    }
}

fn collect_targets(
    targets: &mut dyn Iterator<Item = Target>,
    needed: usize,
) -> Option<Vec<Target>> {
    let targets: Vec<_> = targets.collect();
    (targets.len() >= needed).then_some(targets)
}

fn enough_targets(targets: &mut dyn Iterator<Item = Target>, needed: usize) -> Option<()> {
    targets.nth(needed - 1).map(|_| ())
}

fn target_actions(
    chooser: PlayerId,
    targets: impl IntoIterator<Item = Target>,
    can_decline: bool,
    focus: Vec<PublicId>,
) -> ActionSpace {
    ActionSpace {
        player: Some(chooser),
        kind: ActionSpaceKind::ChooseTarget,
        actions: targets
            .into_iter()
            .map(|target| Action::ChooseTarget {
                player: chooser,
                target,
            })
            .chain(can_decline.then_some(Action::Decline { player: chooser }))
            .collect(),
        focus,
    }
}

impl Game {
    fn activation_target_context<'a>(
        &self,
        controller: PlayerId,
        source: ActivationSource,
        index: usize,
        ability: &'a EffectiveActivation,
        x: i32,
        spent: &'a PaymentReceipt,
    ) -> TargetContext<'a> {
        static NO_COSTS: AnnouncedCosts = AnnouncedCosts::NONE;
        TargetContext {
            controller,
            identity: self
                .activation_object(source)
                .map(|object| AbilitySource::new(object, Some(object))),
            x,
            triggering_amount: 0,
            spent,
            announced_costs: &NO_COSTS,
            follows_departure: false,
            trigger_context: None,
            triggering_player: None,
            producer: TargetProducer::Activation {
                source,
                index,
                ability,
            },
            remembered: &[],
        }
    }

    /// Unresolved availability checks have no chosen prefix. For spells they
    /// also precede price checks, and related clauses count their raw candidates
    /// here while predecessor clauses test their forward relation.
    fn clause_candidates<'r, R>(
        &self,
        context: TargetContext,
        requirements: &[BoundClause<'r>],
        targets: &TargetAnnouncement,
        availability: bool,
        read: impl FnOnce(&mut dyn Iterator<Item = Target>) -> R,
    ) -> R {
        let identity = context.identity;
        // Only a trigger can belong to no object (CR 309.4).
        if identity.is_none() && !matches!(context.producer, TargetProducer::Trigger) {
            return read(&mut std::iter::empty());
        }
        let clause = requirements[targets.cursor];
        let player = context.controller;
        let spell = match context.producer {
            TargetProducer::Spell { object, cast } => Some((object, cast)),
            _ => None,
        };
        let targeting = match spell {
            Some((object, cast)) => {
                self.spell_targeting_source(player, cast.spell(&self.state[object]))
            }
            None => self.ability_targeting_source(player, identity),
        };
        let linked_set = match context.producer {
            TargetProducer::Activation { ability, .. } => ability.linked_set,
            _ => None,
        };
        let raw = |requirement: BoundClause<'r>| {
            self.targets_for_characteristics(
                requirement,
                identity,
                linked_set,
                targeting,
                context.x,
                context.spent,
                context.follows_departure,
                context.trigger_context,
                context.triggering_player,
            )
            .filter(|target| {
                // CR 601.2a/c: the card being cast is already on the stack, so
                // it cannot be chosen from its former graveyard or exile zone.
                spell.is_none_or(|(object, _)| match *target {
                    Target::StackSpell(other) => other != object,
                    Target::GraveyardCard(other) | Target::ExiledCard(other) => {
                        other != object && self.state.card_id(other) != self.state.card_id(object)
                    }
                    _ => true,
                })
            })
        };
        let pricing = match context.producer {
            TargetProducer::Activation {
                source,
                index,
                ability,
            } if self.activation_priced_by_targets(player, ability)
                && !self.activation_has_free_alternative(
                    player,
                    identity.map(AbilitySource::object),
                    ability,
                ) =>
            {
                let mana = ability
                    .mana_cost
                    .with_x(u8::try_from(context.x).unwrap_or(u8::MAX));
                Some((
                    Operation::activation(source, index, ability, context.x),
                    ability,
                    mana,
                ))
            }
            _ => None,
        };
        // Availability prices each candidate alone. Only a grantor host earns
        // the generic reduction, and a reduction never raises the price, so
        // price the grantors first: if none is funded, no host is. Every other
        // host pays the untargeted price, priced once and only when needed.
        let untargeted_payable = std::cell::OnceCell::new();
        let untargeted_funded = || {
            *untargeted_payable.get_or_init(|| {
                let (operation, ability, mana) =
                    pricing.as_ref().expect("self-discount implies pricing");
                let cost = self.price_activation_targets(
                    player,
                    identity.map(AbilitySource::object),
                    ability,
                    std::iter::empty(),
                    mana.clone(),
                );
                self.can_pay_announced_activation(player, &cost, operation)
            })
        };
        let self_discount = pricing
            .as_ref()
            .filter(|_| availability && targets.answers.chosen.is_empty())
            .and_then(|(operation, ability, mana)| {
                let grantors =
                    self.activation_self_discount_hosts(player, identity?.object(), ability)?;
                let priced = grantors
                    .into_iter()
                    .map(|host| {
                        let cost = self.price_activation_targets(
                            player,
                            identity.map(AbilitySource::object),
                            ability,
                            std::iter::once(host),
                            mana.clone(),
                        );
                        (
                            host,
                            self.can_pay_announced_activation(player, &cost, operation),
                        )
                    })
                    .collect::<Vec<_>>();
                Some(priced)
            });
        if let Some(grantors) = &self_discount {
            let none_funded = grantors.iter().all(|&(_, funded)| !funded);
            if none_funded && (!grantors.is_empty() || !untargeted_funded()) {
                return read(&mut std::iter::empty());
            }
        }
        let host_funded = |target: Target| {
            let Some(grantors) = &self_discount else {
                return true;
            };
            match grantors.iter().find(|&&(host, _)| host == target) {
                Some(&(_, funded)) => funded,
                None => untargeted_funded(),
            }
        };
        let mut payable = BTreeMap::new();
        let chosen = targets.clause_targets(clause.id);
        let can_add = self.clause_target_filter(clause, player, context.x, chosen.clone());
        let check_relation = !availability
            || clause.relation().is_none()
            || (matches!(context.producer, TargetProducer::Activation { .. })
                && clause.relation() == Some(TargetRelation::OtherThanHost));
        let mut spell_payable = spell.filter(|_| !availability).and_then(|(object, cast)| {
            self.spell_target_filter(player, object, cast, &targets.answers.chosen)
        });
        let mut eligible = raw(clause).filter(|&target| {
            if !host_funded(target) {
                return false;
            }
            if clause.relation() == Some(TargetRelation::OtherThanTargeted)
                && self
                    .target_object(target)
                    .is_some_and(|object| context.remembered.iter().any(|b| b.object == object))
            {
                return false;
            }
            can_add(target)
                && (!check_relation
                    || self.relations_admit(
                        requirements,
                        targets.cursor,
                        target,
                        targets.pairs(),
                        raw,
                        |later| context.minimum(later),
                    ))
                && spell_payable.as_mut().is_none_or(|payable| payable(target))
                && pricing.as_ref().is_none_or(|(operation, ability, mana)| {
                    let mut priced = || {
                        let cost = self.price_activation_targets(
                            player,
                            identity.map(AbilitySource::object),
                            ability,
                            targets.answers.chosen.iter().copied().chain([target]),
                            mana.clone(),
                        );
                        *payable.entry(cost.generic()).or_insert_with(|| {
                            self.can_pay_announced_activation(player, &cost, operation)
                        })
                    };
                    if self_discount.is_none() {
                        return priced();
                    }
                    debug_assert!(priced(), "self-discount price for {target:?}");
                    true
                })
        });
        let look_for_partner = clause.needs_partner();
        if !look_for_partner || targets.current_count(clause.id) + 1 >= context.minimum(clause) {
            return read(&mut eligible);
        }
        let eligible: Vec<_> = eligible.collect();
        read(&mut eligible.iter().copied().filter(|&target| {
            let can_add_partner = self.clause_target_filter(
                clause,
                player,
                context.x,
                chosen.clone().chain([target]),
            );
            eligible.iter().copied().any(can_add_partner)
        }))
    }

    fn clause_available(
        &self,
        context: TargetContext,
        requirements: &[BoundClause<'_>],
        index: usize,
        hint: &mut Option<Target>,
    ) -> bool {
        let clause = requirements[index];
        if context.chooser(clause).is_none() {
            return false;
        }
        let min = context.minimum(clause);
        if min == 0 {
            return true;
        }
        if self.target_limit(context, clause).0 < min {
            return false;
        }
        let mut remember = false;
        // With one required target and no other clauses there is no partner,
        // later relation or previous selection to check (CR 601.2c).
        if requirements.len() == 1
            && min == 1
            && clause.condition().is_none()
            && !clause.another()
            && clause.relation().is_none()
            && clause.together().is_none()
            && clause.total_mana_value_at_most().is_none()
            && clause.max_mana_value().is_none()
            && clause.exact_mana_value().is_none()
        {
            if let TargetProducer::Spell { object, cast } = context.producer {
                if let Some(available) = self.simple_spell_target_available(
                    context.controller,
                    object,
                    cast.spell(&self.state[object]),
                    clause.spec,
                ) {
                    return available;
                }
            }
            if let TargetProducer::Activation { ability, .. } = context.producer {
                // CR 702.16. A previous source's target is only a candidate.
                // Recheck protection and all other restrictions for this source.
                if context.identity.is_some()
                    && !self.activation_priced_by_targets(context.controller, ability)
                {
                    remember = true;
                    if let Some(target @ Target::Permanent(_)) = *hint {
                        if self.target_fits_clause(
                            target,
                            clause,
                            &self.ability_targeting_source(context.controller, context.identity),
                            context.identity,
                            ability.linked_set,
                            context.x,
                            context.spent,
                            context.follows_departure,
                            context.trigger_context,
                            context.triggering_player,
                            context.remembered,
                        ) {
                            return true;
                        }
                    }
                }
            }
        }
        self.clause_candidates(
            context,
            requirements,
            &TargetAnnouncement {
                cursor: index,
                ..TargetAnnouncement::default()
            },
            true,
            |targets| {
                let found = targets.nth(min - 1);
                if remember {
                    *hint = found;
                }
                found.is_some()
            },
        )
    }

    pub(super) fn spell_targets_available(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        requirements: &[BoundClause<'_>],
    ) -> bool {
        self.targets_available(TargetContext::spell(player, object, cast), requirements)
    }

    pub(crate) fn activation_targets_available(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: i32,
        hint: &mut Option<Target>,
    ) -> bool {
        if ability.effects.modes().is_some() {
            return !matches!(
                self.activation_mode_selection(player, source, ability_index, ability, x, &[]),
                super::modes::ModeSelection::Impossible
            );
        }
        self.activation_selection_available(player, source, ability_index, ability, x, &[], hint)
    }

    pub(super) fn activation_selection_available(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: i32,
        chosen: &[usize],
        hint: &mut Option<Target>,
    ) -> bool {
        let context = self.activation_target_context(
            player,
            source,
            ability_index,
            ability,
            x,
            PaymentReceipt::none(),
        );
        let clauses = ability.target_clauses_for_modes(chosen);
        let options = self.activation_unattach_options(context, &clauses);
        match options {
            Some(mut options) => options.next().is_some(),
            None if clauses.len() == 1 => self.clause_available(context, &clauses, 0, hint),
            None => self.targets_available(context, &clauses),
        }
    }

    /// CR 602.2b, 601.2d. If a division reads the Equipment's mana value,
    /// announce which Equipment to unattach before offering any targets.
    fn activation_unattach_options<'a>(
        &'a self,
        context: TargetContext<'a>,
        clauses: &'a [BoundClause<'a>],
    ) -> Option<impl Iterator<Item = ObjectId> + 'a> {
        let TargetProducer::Activation { ability, .. } = context.producer else {
            return None;
        };
        let predicate = ability.costs.iter().find_map(|cost| match cost {
            PaymentCost::Unattach(predicate) => Some(predicate),
            _ => None,
        })?;
        if !clauses.iter().any(|clause| matches!(
            clause.division(),
            Some(EffectValue::Property { of, .. }) if matches!(**of, ObjectSelector::Paid(How::Unattached))
        )) {
            return None;
        }
        let frame = Frame::at_announcement(context.controller, None, context.x, false);
        let equipment = self.cost_objects(
            context.controller,
            context.identity.map(AbilitySource::object),
            &frame,
            &CostComponent::Unattach(predicate.clone()),
            PaymentReceipt::none(),
            &[],
        );
        Some(equipment.into_iter().filter(move |&object| {
            let mut spent = PaymentReceipt::default();
            spent.contribute(object, How::Unattached, Toward::Printed);
            self.targets_available(
                TargetContext {
                    spent: &spent,
                    ..context
                },
                clauses,
            )
        }))
    }

    pub(super) fn begin_activation_targets(
        &mut self,
        mut t: ActivatedTargeting,
    ) -> Result<(), AgentError> {
        let context = self.activation_target_context(
            t.player,
            t.source,
            t.ability_index,
            &t.ability,
            t.x,
            &t.spent,
        );
        let clauses = t.bound.clauses();
        let options = self
            .activation_unattach_options(context, &clauses)
            .map(Vec::from_iter);
        if let Some(options) = options {
            drop(clauses);
            if options.is_empty() {
                return Err(AgentError("no legal ability targets".into()));
            }
            self.pending_choice = Some(PendingChoice::ActivationUnattach {
                player: t.player,
                source: t.source,
                ability_index: t.ability_index,
                ability: t.ability,
                copiable_ability: t.copiable_ability,
                x: t.x,
                bound: t.bound,
                options,
            });
            return Ok(());
        }
        if !self.targets_available(context, &clauses) {
            return Err(AgentError("no legal ability targets".into()));
        }
        let step = self.advance_target_announcement(
            context,
            &clauses,
            &mut t.targets,
            false,
            enough_targets,
        );
        drop(clauses);
        self.resume_activation_targets(t, step)
    }

    pub(super) fn trigger_mode_targets_available(
        &self,
        trigger: &PendingTrigger,
        requirements: &[BoundClause<'_>],
    ) -> bool {
        self.targets_available(TargetContext::trigger(trigger), requirements)
    }

    fn targets_available(&self, context: TargetContext, requirements: &[BoundClause<'_>]) -> bool {
        (0..requirements.len())
            .all(|index| self.clause_available(context, requirements, index, &mut None))
    }

    /// Each divided target must receive at least one share (CR 601.2d).
    fn target_limit(&self, context: TargetContext, clause: BoundClause) -> (usize, Option<i32>) {
        let mut max = clause.max_for(context.x, context.announced_costs);
        let announcement = || {
            let mut frame = Frame::at_announcement(
                context.controller,
                context
                    .identity
                    .map(|source| AbilitySource::exact(source.object())),
                context.x,
                context.follows_departure,
            );
            frame.env_mut().triggering_amount = context.triggering_amount;
            frame.env_mut().spent = context.spent.clone();
            frame.env_mut().announced_costs = context.announced_costs.clone();
            frame
        };
        if let Some(value) = clause.max_value() {
            max = max.min(self.effect_value(value, &announcement()).max(0) as usize);
        }
        let division = clause
            .division()
            .map(|amount| self.effect_value(amount, &announcement()).max(0));
        (
            division.map_or(max, |total| max.min(total as usize)),
            division,
        )
    }

    /// Declining the last clause fixes the spell's targets, so the price they
    /// leave (a "costs less if it targets ..." discount lost) must stay payable.
    fn decline_leaves_cost_payable(
        &self,
        context: TargetContext,
        requirements: &[BoundClause<'_>],
        targets: &TargetAnnouncement,
    ) -> bool {
        match context.producer {
            TargetProducer::Spell { object, cast }
                if targets.cursor + 1 == requirements.len()
                    && (self.spell_priced_by_targets(object, cast)
                        || cast.additional_cost.is_some()) =>
            {
                self.can_pay_cast_with_targets(
                    context.controller,
                    object,
                    cast,
                    Some(&targets.answers.chosen),
                )
            }
            _ => true,
        }
    }

    fn may_decline(
        &self,
        context: TargetContext,
        requirements: &[BoundClause<'_>],
        targets: &TargetAnnouncement,
        clause: BoundClause<'_>,
        count: usize,
        max: usize,
    ) -> bool {
        context.can_decline(clause, count, max)
            && self.decline_leaves_cost_payable(context, requirements, targets)
    }

    fn advance_target_announcement<T>(
        &self,
        context: TargetContext,
        requirements: &[BoundClause<'_>],
        targets: &mut TargetAnnouncement,
        mut declined: bool,
        mut read: impl FnMut(&mut dyn Iterator<Item = Target>, usize) -> Option<T>,
    ) -> TargetStep<T> {
        while let Some(&clause) = requirements.get(targets.cursor) {
            let Some(chooser) = context.chooser(clause) else {
                return TargetStep::Impossible;
            };
            let count = targets.current_count(clause.id);
            let min = context.minimum(clause);
            let (max, division) = self.target_limit(context, clause);
            if count == 0 && max < min {
                return TargetStep::Impossible;
            }
            if !declined && count < max {
                let needed = min.saturating_sub(count).max(1);
                let legal =
                    self.clause_candidates(context, requirements, targets, false, |targets| {
                        read(targets, needed)
                    });
                if let Some(legal_targets) = legal {
                    return TargetStep::Offer(TargetOffer {
                        chooser,
                        legal_targets,
                        can_decline: self.may_decline(
                            context,
                            requirements,
                            targets,
                            clause,
                            count,
                            max,
                        ),
                    });
                }
                if count == 0 && min > 0 {
                    return TargetStep::Impossible;
                }
            }
            debug_assert!(count >= min, "offered target cannot complete its clause");
            if let Some(total) = division.filter(|_| count > 0) {
                return TargetStep::Divide {
                    slots: targets.clause_slots(clause.id).collect(),
                    total,
                };
            }
            targets.cursor += 1;
            declined = false;
        }
        TargetStep::Complete
    }

    /// Apply a target or decline to the active clause before advancing it.
    fn select_clause_target<T>(
        &self,
        context: TargetContext,
        bound: &BoundProgram,
        targets: &mut TargetAnnouncement,
        actor: PlayerId,
        target: Option<Target>,
        cached: Option<&[Target]>,
        read: impl FnMut(&mut dyn Iterator<Item = Target>, usize) -> Option<T>,
    ) -> Result<TargetStep<T>, AgentError> {
        let requirements = &bound.clauses();
        let clause = *requirements
            .get(targets.cursor)
            .ok_or_else(|| AgentError("no target clause is pending".into()))?;
        if Some(actor) != context.chooser(clause) {
            return Err(AgentError("wrong player for target choice".into()));
        }
        let count = targets.current_count(clause.id);
        let (max, _) = self.target_limit(context, clause);
        if let Some(target) = target {
            if count >= max
                || !cached.map_or_else(
                    || {
                        self.clause_candidates(
                            context,
                            requirements,
                            targets,
                            false,
                            |mut targets| {
                                Iterator::any(&mut targets, |candidate| candidate == target)
                            },
                        )
                    },
                    |legal| legal.contains(&target),
                )
            {
                return Err(AgentError("illegal target choice".into()));
            }
            targets.choose(bound, clause.id, target);
        } else if !self.may_decline(context, requirements, targets, clause, count, max) {
            return Err(AgentError("cannot decline target choice".into()));
        }
        Ok(
            self.advance_target_announcement(
                context,
                requirements,
                targets,
                target.is_none(),
                read,
            ),
        )
    }

    pub(super) fn spell_target_action_space(
        &self,
        targeting: &SpellTargeting,
        legal: &[Target],
    ) -> Option<ActionSpace> {
        let context = TargetContext::spell(targeting.player, targeting.object, &targeting.cast);
        let requirements = targeting.bound.clauses();
        let clause = *requirements.get(targeting.targets.cursor)?;
        // A populated cache already proves that the clause has room for a target.
        let can_decline = targeting.targets.current_count(clause.id) >= context.minimum(clause)
            && self.decline_leaves_cost_payable(context, &requirements, &targeting.targets);
        Some(target_actions(
            context.chooser(clause)?,
            legal.iter().copied(),
            can_decline,
            vec![self.state[targeting.object].id],
        ))
    }

    pub(super) fn activation_target_action_space(
        &self,
        targeting: &ActivatedTargeting,
    ) -> Option<ActionSpace> {
        let context = self.activation_target_context(
            targeting.player,
            targeting.source,
            targeting.ability_index,
            &targeting.ability,
            targeting.x,
            &targeting.spent,
        );
        let targets = &targeting.targets;
        let requirements = targeting.bound.clauses();
        let clause = *requirements.get(targets.cursor)?;
        let can_decline = targets.current_count(clause.id) >= context.minimum(clause);
        let chooser = context.chooser(clause)?;
        Some(
            self.clause_candidates(context, &requirements, targets, false, |legal| {
                target_actions(chooser, legal, can_decline, Vec::new())
            }),
        )
    }

    pub(super) fn advance_target_selection(
        &mut self,
        mut targeting: SpellTargeting,
    ) -> Result<(), AgentError> {
        let context = TargetContext::spell(targeting.player, targeting.object, &targeting.cast);
        let step = {
            let requirements = targeting.bound.clauses();
            self.advance_target_announcement(
                context,
                &requirements,
                &mut targeting.targets,
                false,
                collect_targets,
            )
        };
        self.resume_spell_targets(targeting, step)
    }

    fn resume_spell_targets(
        &mut self,
        targeting: SpellTargeting,
        step: TargetStep,
    ) -> Result<(), AgentError> {
        match step {
            TargetStep::Offer(offer) => {
                self.pending_choice = Some(PendingChoice::ChooseTargets {
                    targeting,
                    legal_targets: offer.legal_targets,
                });
                Ok(())
            }
            TargetStep::Divide { slots, total } => {
                self.begin_division(slots, total, DivisionParent::Spell(targeting))
            }
            TargetStep::Impossible => Err(AgentError("no legal targets".into())),
            TargetStep::Complete => self.finish_casting(targeting),
        }
    }

    pub(super) fn advance_activation_targets(
        &mut self,
        mut targeting: ActivatedTargeting,
    ) -> Result<(), AgentError> {
        let context = self.activation_target_context(
            targeting.player,
            targeting.source,
            targeting.ability_index,
            &targeting.ability,
            targeting.x,
            &targeting.spent,
        );
        let step = self.advance_target_announcement(
            context,
            &targeting.bound.clauses(),
            &mut targeting.targets,
            false,
            enough_targets,
        );
        self.resume_activation_targets(targeting, step)
    }

    fn resume_activation_targets(
        &mut self,
        targeting: ActivatedTargeting,
        step: TargetStep<()>,
    ) -> Result<(), AgentError> {
        match step {
            TargetStep::Offer(_) => {
                self.pending_choice = Some(PendingChoice::ActivatedTarget(targeting));
                Ok(())
            }
            TargetStep::Divide { slots, total } => {
                self.begin_division(slots, total, DivisionParent::Activation(targeting))
            }
            TargetStep::Impossible => Err(AgentError("no legal ability targets".into())),
            TargetStep::Complete => self.pay_activation(targeting),
        }
    }

    pub(super) fn announcement_target_action(
        &mut self,
        actor: PlayerId,
        target: Option<Target>,
    ) -> Result<(), AgentError> {
        match self.pending_choice.take() {
            Some(PendingChoice::ChooseTargets {
                mut targeting,
                legal_targets,
            }) => {
                let step = {
                    let context =
                        TargetContext::spell(targeting.player, targeting.object, &targeting.cast);
                    self.select_clause_target(
                        context,
                        &targeting.bound,
                        &mut targeting.targets,
                        actor,
                        target,
                        Some(&legal_targets),
                        collect_targets,
                    )
                };
                match step {
                    Ok(step) => self.resume_spell_targets(targeting, step),
                    Err(err) => {
                        self.pending_choice = Some(PendingChoice::ChooseTargets {
                            targeting,
                            legal_targets,
                        });
                        Err(err)
                    }
                }
            }
            Some(PendingChoice::ActivatedTarget(mut targeting)) => {
                let context = self.activation_target_context(
                    targeting.player,
                    targeting.source,
                    targeting.ability_index,
                    &targeting.ability,
                    targeting.x,
                    &targeting.spent,
                );
                let step = self.select_clause_target(
                    context,
                    &targeting.bound,
                    &mut targeting.targets,
                    actor,
                    target,
                    None,
                    enough_targets,
                );
                match step {
                    Ok(step) => self.resume_activation_targets(targeting, step),
                    Err(err) => {
                        self.pending_choice = Some(PendingChoice::ActivatedTarget(targeting));
                        Err(err)
                    }
                }
            }
            pending => {
                self.pending_choice = pending;
                Err(AgentError("no target announcement is pending".into()))
            }
        }
    }

    pub(super) fn advance_trigger_targets(&self, trigger: &mut PendingTrigger) -> TargetStep {
        let mut targets = std::mem::take(&mut trigger.targets);
        let step = self.advance_target_announcement(
            TargetContext::trigger(trigger),
            &trigger.bound.clauses(),
            &mut targets,
            false,
            collect_targets,
        );
        trigger.targets = targets;
        step
    }

    pub(crate) fn trigger_target_action(
        &mut self,
        actor: PlayerId,
        target: Option<Target>,
    ) -> Result<(), AgentError> {
        if self.pending_choice.is_some()
            || self
                .placing_trigger()
                .is_some_and(|trigger| self.pending_mode_rule(trigger).is_some())
        {
            return Err(AgentError("no trigger target choice is pending".into()));
        }
        let mut trigger = self
            .state
            .trigger_placement_mut()
            .as_mut()
            .and_then(|placement| placement.placing.take())
            .ok_or_else(|| AgentError("no trigger target choice is pending".into()))?;
        let mut targets = std::mem::take(&mut trigger.targets);
        let step = self.select_clause_target(
            TargetContext::trigger(&trigger),
            &trigger.bound,
            &mut targets,
            actor,
            target,
            None,
            enough_targets,
        );
        trigger.targets = targets;
        match step {
            Ok(TargetStep::Divide { slots, total }) => {
                self.begin_trigger_division(trigger, slots, total);
                Ok(())
            }
            Ok(TargetStep::Impossible) => Ok(()),
            step => {
                self.state.trigger_placement_mut().as_mut().unwrap().placing = Some(trigger);
                step.map(|_| ())
            }
        }
    }

    pub(super) fn begin_trigger_division(
        &mut self,
        trigger: PendingTrigger,
        slots: Vec<usize>,
        total: i32,
    ) {
        let parent = DivisionParent::Trigger {
            player: trigger.controller,
            targets: trigger.targets.clone(),
        };
        self.state.trigger_placement_mut().as_mut().unwrap().placing = Some(trigger);
        self.begin_division(slots, total, parent)
            .expect("trigger division resumes placement");
    }

    fn finish_division_parent(&mut self, parent: DivisionParent) -> Result<(), AgentError> {
        match parent {
            DivisionParent::Spell(mut targeting) => {
                targeting.targets.cursor += 1;
                self.advance_target_selection(targeting)
            }
            DivisionParent::Activation(mut targeting) => {
                targeting.targets.cursor += 1;
                self.advance_activation_targets(targeting)
            }
            DivisionParent::Trigger { targets, .. } => {
                let trigger = self
                    .placing_trigger_mut()
                    .expect("dividing a placing trigger");
                trigger.targets.answers.divisions = targets.answers.divisions;
                trigger.targets.cursor += 1;
                Ok(())
            }
        }
    }

    /// Distinctness, the announced X budget and "that share a creature
    /// type" apply within one clause while choosing targets, including when
    /// replacing one chosen slot.
    pub(super) fn clause_target_filter<'a>(
        &'a self,
        requirement: impl Into<BoundClause<'a>>,
        controller: PlayerId,
        x: i32,
        chosen: impl Iterator<Item = Target> + Clone + 'a,
    ) -> impl Fn(Target) -> bool + 'a {
        let requirement = requirement.into();
        let chosen_names = if requirement.together() == Some(TargetsTogether::DistinctNames) {
            self.distinct_target_names(chosen.clone())
        } else {
            None
        };
        move |target| {
            !chosen.clone().any(|previous| previous == target)
                && requirement.total_mana_value_at_most().is_none_or(|limit| {
                    let frame = Frame::at_announcement(controller, None, x, false);
                    let total: u32 = chosen
                        .clone()
                        .chain([target])
                        .map(|target| self.target_mana_value(target))
                        .sum();
                    i64::from(total) <= i64::from(self.effect_value(limit, &frame))
                })
                && match requirement.together() {
                    Some(TargetsTogether::DistinctNames) => {
                        chosen_names.as_ref().is_some_and(|names| {
                            names.is_empty()
                                || self
                                    .last_known_name(target)
                                    .is_none_or(|name| !names.contains(&name))
                        })
                    }
                    Some(together) => {
                        self.targets_hold_together(together, chosen.clone().chain([target]))
                    }
                    None => true,
                }
        }
    }

    /// Whether `target`, in clause `clause`, keeps the clause's relation to
    /// the targets `others` holds as `(clause, target)` pairs. Controllers
    /// are last known (CR 608.2h) so a departed target still compares.
    pub(crate) fn relation_admits(
        &self,
        requirement: BoundClause<'_>,
        target: Target,
        others: impl IntoIterator<Item = (ClauseId, Target)>,
    ) -> bool {
        let Some(relation) = requirement.relation() else {
            return true;
        };
        let clause = usize::from(requirement.id.local);
        let mut others = others
            .into_iter()
            .filter(|(id, _)| id.segment == requirement.id.segment)
            .map(|(id, target)| (usize::from(id.local), target));
        match relation {
            TargetRelation::DistinctFromEarlier => {
                others.all(|(other, chosen)| other >= clause || chosen != target)
            }
            TargetRelation::OtherThanHost
            | TargetRelation::OtherThanTargeted
            | TargetRelation::OtherThanTriggering => true,
            TargetRelation::AttachedToEarlier(host) => others
                .filter(|(other, _)| *other == host)
                .any(|(_, chosen)| self.target_attached_to(target, chosen)),
            TargetRelation::OwnedByEarlier(host) => self
                .target_object(target)
                .and_then(|object| self.state.object(object).ok())
                .is_some_and(|object| {
                    others.any(|(other, chosen)| {
                        other == host && chosen == Target::Player(object.owner)
                    })
                }),
            TargetRelation::OwnedByControllerOf(host) => self
                .target_object(target)
                .and_then(|object| self.state.object(object).ok())
                .is_some_and(|object| {
                    others.any(|(other, chosen)| {
                        other == host
                            && self.target_last_known_controller(chosen) == Some(object.owner)
                    })
                }),
            TargetRelation::SameControllerAs(other_clause) => {
                let mine = self.target_last_known_controller(target);
                mine.is_some()
                    && others
                        .filter(|(other, _)| *other == other_clause)
                        .any(|(_, chosen)| match chosen {
                            Target::Player(player) => Some(player) == mine,
                            _ => self.target_last_known_controller(chosen) == mine,
                        })
            }
            TargetRelation::DifferentControllerFrom(other_clause) => {
                let mine = self.target_last_known_controller(target);
                mine.is_some()
                    && others
                        .filter(|(other, _)| *other == other_clause)
                        .all(|(_, chosen)| self.target_last_known_controller(chosen) != mine)
            }
        }
    }

    /// Adding `target` to clause `clause` while choosing: it relates to the
    /// earlier `chosen` targets, and every later required clause whose
    /// relation reads this one keeps a candidate (`candidates`) relating to
    /// the choice. Lookahead is one clause deep, as relations name one
    /// earlier clause.
    fn relations_admit<'a, I: Iterator<Item = Target>>(
        &self,
        requirements: &[BoundClause<'a>],
        clause: usize,
        target: Target,
        chosen: impl Iterator<Item = (ClauseId, Target)> + Clone,
        candidates: impl Fn(BoundClause<'a>) -> I,
        minimum: impl Fn(BoundClause) -> usize,
    ) -> bool {
        let Some(&requirement) = requirements.get(clause) else {
            return true;
        };
        if !self.relation_admits(requirement, target, chosen.clone()) {
            return false;
        }
        let with = chosen.chain([(requirement.id, target)]);
        requirements
            .iter()
            .skip(clause + 1)
            .take_while(|later| later.id.segment == requirement.id.segment)
            .filter(|later| {
                minimum(**later) > 0
                    && match later.relation() {
                        Some(TargetRelation::DistinctFromEarlier) => true,
                        Some(
                            TargetRelation::AttachedToEarlier(host)
                            | TargetRelation::DifferentControllerFrom(host)
                            | TargetRelation::SameControllerAs(host)
                            | TargetRelation::OwnedByEarlier(host)
                            | TargetRelation::OwnedByControllerOf(host),
                        ) => host == usize::from(requirement.id.local),
                        Some(
                            TargetRelation::OtherThanHost
                            | TargetRelation::OtherThanTargeted
                            | TargetRelation::OtherThanTriggering,
                        )
                        | None => false,
                    }
            })
            .all(|later| {
                candidates(*later)
                    .any(|candidate| self.relation_admits(*later, candidate, with.clone()))
            })
    }

    /// Whether permanent target `attachment` is attached to permanent
    /// target `host` now.
    fn target_attached_to(&self, attachment: Target, host: Target) -> bool {
        let (Target::Permanent(attachment), Target::Permanent(host)) = (attachment, host) else {
            return false;
        };
        let Some(host) = self.permanent_object(host) else {
            return false;
        };
        self.state.permanents[attachment]
            .as_ref()
            .is_some_and(|permanent| permanent.attached_object() == Some(host))
    }

    /// A permanent target's controller, or its last known controller.
    fn target_last_known_controller(&self, target: Target) -> Option<PlayerId> {
        match target {
            Target::Permanent(id) => self.last_known_controller(id),
            _ => None,
        }
    }

    pub(crate) fn target_mana_value(&self, target: Target) -> u32 {
        match target {
            Target::GraveyardCard(object) | Target::ExiledCard(object) => {
                u32::from(self.object_mana_value(object))
            }
            Target::Permanent(id) => self.state.permanents[id]
                .as_ref()
                .map_or(0, |p| u32::from(self.object_mana_value(p.object))),
            Target::StackSpell(object_id) => u32::from(self.object_mana_value(object_id)),
            _ => 0,
        }
    }

    /// Begin sequential amount assignment for the clause's chosen `slots`
    /// summing to `total`, auto-assigning when no real choice exists (1 target
    /// or every target forced to 1).
    fn begin_division(
        &mut self,
        slots: Vec<usize>,
        total: i32,
        mut parent: DivisionParent,
    ) -> Result<(), AgentError> {
        let chosen_len = parent.chosen().len();
        let divisions = parent.divisions_mut();
        if divisions.len() < chosen_len {
            divisions.resize(chosen_len, 0);
        }
        self.advance_division(slots, 0, total, parent)
    }

    /// Auto-assign remaining slots when no choice remains, otherwise suspend on
    /// `PendingChoice::DivideAmount`.
    fn advance_division(
        &mut self,
        slots: Vec<usize>,
        next: usize,
        remaining: i32,
        mut parent: DivisionParent,
    ) -> Result<(), AgentError> {
        let rem_targets = (slots.len() - next) as i32;
        if rem_targets == 1 {
            parent.divisions_mut()[slots[next]] = remaining;
            return self.finish_division_parent(parent);
        }
        if remaining <= rem_targets {
            let divisions = parent.divisions_mut();
            for &slot in &slots[next..] {
                divisions[slot] = 1;
            }
            return self.finish_division_parent(parent);
        }
        self.pending_choice = Some(PendingChoice::DivideAmount {
            player: parent.player(),
            slots,
            next,
            remaining,
            parent: Box::new(parent),
        });
        Ok(())
    }

    /// Assign `mode` as the divided amount for the current target slot.
    pub(crate) fn choose_division_amount(
        &mut self,
        actor: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        if !matches!(
            self.pending_choice,
            Some(PendingChoice::DivideAmount { .. })
        ) {
            return Err(AgentError("no division choice is pending".into()));
        }
        let Some(PendingChoice::DivideAmount {
            player,
            slots,
            next,
            remaining,
            mut parent,
        }) = self.pending_choice.take()
        else {
            unreachable!("validated division choice");
        };
        let rem_targets = (slots.len() - next) as i32;
        let max_amt = remaining - (rem_targets - 1);
        let amount = i32::try_from(mode).unwrap_or(0);
        if actor != player || amount < 1 || amount > max_amt {
            self.pending_choice = Some(PendingChoice::DivideAmount {
                player,
                slots,
                next,
                remaining,
                parent,
            });
            return Err(AgentError("illegal division amount".into()));
        }
        parent.divisions_mut()[slots[next]] = amount;
        self.advance_division(slots, next + 1, remaining - amount, *parent)
    }
}
