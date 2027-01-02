//! Exact payment transitions when an activation changes what another step reads.

use super::*;
use crate::flow::history_reads::PlayerHistoryFact;
use crate::flow::interchangeable::Representatives;
use crate::flow::payment::{GraveyardExile, GraveyardExileNeed, LifePayment, TapPayment};
use crate::state::payment::Toward;
use crate::state::predicate::GraveyardArrival;
use std::borrow::Cow;

#[derive(Clone)]
pub(super) struct CoupledPayment<'a> {
    game: &'a Game,
    player: PlayerId,
    ordered_taps: bool,
    mana_abilities_closed: bool,
    pub(super) reservations: Vec<SourceReservation>,
    help: HelpSource<'a>,
    pub(super) hand: Option<HandMana>,
    /// Graveyard cost that must remain payable after mana abilities (CR 601.2g-h).
    pub(super) graveyard: Option<GraveyardExile>,
    tapped_return: Option<TappedReturn>,
}

/// A tap and a sacrifice can both pay. A reflective tap can lose types
/// when another land leaves, so its current output only bounds supply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LandSupply {
    Independent,
    UpperBound,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct HelpedCost {
    pub(super) cost: ManaCost,
    pub(super) permissions: CostPermissionContext,
    pub(super) life: LifeCost,
}

impl HelpedCost {
    fn pay_pip(&mut self, color: Color) {
        self.cost = self.cost.less_pip(color);
        self.permissions.waterbend = self
            .permissions
            .waterbend
            .min(self.cost.generic_requirement());
    }

    fn pay_tap(&mut self, payment: TapPayment) {
        self.cost = payment.remaining(&self.cost);
        self.permissions.waterbend = self
            .permissions
            .waterbend
            .min(self.cost.generic_requirement());
    }
}

#[derive(Clone)]
pub(super) enum PaymentCandidate {
    Produce(PermanentId, ManaActivationKind),
    ActivateCard(ObjectId, usize),
    /// A permanent selected for a tap or sacrifice cost.
    Chosen(PermanentId),
    ManaExile(ObjectId),
    EvidenceCard(ObjectId),
    ForageObject(ObjectId),
    PayEvidence,
    HelpTap(PermanentId, TapPayment),
    DelveExile(ObjectId),
    PayLife(LifePayment),
    PayLifeToAddMana,
    Mode(usize),
    Spend(ManaSpendChoice),
}

impl PaymentModel<'_> {
    fn land_outputs(&self) -> Option<&LandOutputs> {
        if !self.scan?.activation_facts.paid_output {
            return None;
        }
        self.sources
            .iter()
            .flat_map(|s| &s.abilities)
            .find_map(|a| a.repeat_outputs.as_deref())
    }

    /// The synchronous prefix uses only simple taps. It is safe when
    /// those taps cannot alter the board that prices or produces mana.
    pub(super) fn exact_tap_model(&self) -> Option<Self> {
        let coupled = self.coupled.as_ref()?;
        if coupled.ordered_taps || coupled.has_auxiliary_costs_or_sources() {
            return None;
        }
        Some(Self {
            coupled: None,
            cache: None,
            ..self.clone()
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaymentCoupling {
    Invariant,
    Sensitive,
    Mutator,
}

fn coupling(
    profile: BoardArithmeticProfile,
    help: Help,
    loses_rules: bool,
    reads_graveyard: bool,
    ability: &ManaActivation,
) -> PaymentCoupling {
    if profile.reads.facts.has(FactMask::MANA)
        || reads_graveyard && ability.facts.sacrifices
        || profile.stateful_tap()
            && (ability.tap_source
                || ability
                    .chosen
                    .as_ref()
                    .is_some_and(|c| c.how == How::Tapped && c.remaining > 0))
        || profile.activation_mutates(ability.facts, help)
    {
        PaymentCoupling::Mutator
    } else if ability.facts.reads
        || profile.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT)
        || loses_rules
        || ability.tap_source && profile.flags.has(PaymentMask::STATEFUL_TRIGGERS)
    {
        PaymentCoupling::Sensitive
    } else {
        PaymentCoupling::Invariant
    }
}

fn any_activation_mutates(
    sources: &[ManaSource],
    profile: BoardArithmeticProfile,
    help: Help,
) -> bool {
    sources
        .iter()
        .flat_map(|source| &source.abilities)
        .any(|ability| profile.activation_mutates(ability.facts, help))
}

impl<'a> CoupledPayment<'a> {
    /// Sacrificing a source may supply a missing graveyard card. The mana
    /// profile alone cannot tell a card from a token or a redirected death.
    /// Keep payment-local bindings distinct even if the board allows a swap.
    pub(super) fn graveyard_source_reps(
        &self,
        sources: &[ManaSource],
        include_simple_taps: bool,
    ) -> Option<Representatives> {
        let graveyard = self.graveyard.as_ref()?;
        let departing = self.game.upfront_departures();
        self.game
            .interchangeable_permanent_reps(sources.iter().map(|source| {
                let candidate = source
                    .abilities
                    .iter()
                    .any(|a| include_simple_taps || !a.automatic)
                    && Some(source.object) != graveyard.source
                    && Some(source.object) != graveyard.excluded
                    && !departing.contains(&source.permanent)
                    && !self
                        .reservations
                        .iter()
                        .any(|r| r.permanent() == source.permanent);
                candidate.then_some(source.permanent)
            }))
    }

    pub(super) fn new(
        game: &'a Game,
        player: PlayerId,
        profile: BoardArithmeticProfile,
        source: HelpSource<'a>,
        scan: &ScannedSources,
        hand: Option<HandMana>,
        graveyard: Option<GraveyardExile>,
        tapped_return: Option<TappedReturn>,
        mana_abilities_closed: bool,
    ) -> Option<Box<Self>> {
        let help = source.live(game, player);
        // The resource filters can remove sources after this check. Keeping a
        // coupled classification is safe even when a reservation does so.
        let ordered_taps = profile.stateful_tap()
            || game
                .state
                .suspended_decision
                .as_ref()
                .is_some_and(|suspended| {
                    matches!(
                        suspended.decision,
                        Decision::OrderReplacement { .. }
                            | Decision::ManaChoice {
                                production: ManaProduction::Split { .. },
                                ..
                            }
                    ) || suspended
                        .decisions()
                        .any(|decision| upfront_mutates(game, profile, help, decision))
                });
        let coupled = Self::activations_coupled(game, player, profile, help, scan);
        if !(hand.is_some()
            || ordered_taps
            || graveyard.is_some()
            || tapped_return.is_some()
            || coupled)
        {
            return None;
        }
        Some(Box::new(Self {
            game,
            player,
            ordered_taps,
            mana_abilities_closed,
            reservations: Vec::new(),
            help: source,
            hand,
            graveyard,
            tapped_return,
        }))
    }

    pub(super) fn activations_coupled(
        game: &Game,
        player: PlayerId,
        profile: BoardArithmeticProfile,
        help: Help,
        scan: &ScannedSources,
    ) -> bool {
        let activation_mutates = profile.activation_mutates(scan.activation_facts, help);
        debug_assert_eq!(
            activation_mutates,
            any_activation_mutates(&scan.sources, profile, help)
        );
        activation_mutates || game.life_to_mana_permission(player).is_some()
    }

    pub(super) fn has_auxiliary_costs_or_sources(&self) -> bool {
        self.graveyard.is_some() || self.tapped_return.is_some() || self.hand.is_some()
    }

    pub(super) fn mana_abilities_open(&self, obligations: &[Obligation]) -> bool {
        !self.mana_abilities_closed
            && !matches!(obligations.first(), Some(Obligation::Helped(helped))
                if !helped.permissions.stage.mana_abilities_open())
    }

    fn needs_coupled_mana(&self, sources: &[ManaSource], profile: BoardArithmeticProfile) -> bool {
        self.ordered_taps
            || self.hand.is_some()
            || self.graveyard.is_some()
            || self.game.life_to_mana_permission(self.player).is_some()
            || any_activation_mutates(sources, profile, self.help.live(self.game, self.player))
    }

    fn leaves(&self, game: &Game) -> impl Fn(PermanentId) -> bool + '_ {
        let upfront = game.upfront_departures();
        move |id| {
            upfront.contains(&id)
                || self
                    .reservations
                    .iter()
                    .any(|r| r.permanent() == id && r.leaves())
        }
    }

    fn tapped_return_holds(&self, game: &Game, eligible: impl Fn(PermanentId) -> bool) -> bool {
        self.tapped_return.as_ref().is_none_or(|need| {
            let leaves = self.leaves(game);
            game.tapped_return_holds(
                self.player,
                &need.cost,
                need.source,
                need.excluded,
                need.toward,
                |id| !leaves(id) && eligible(id),
            )
        })
    }

    /// An existing return that no payment transition can take away leaves
    /// only the ordinary, independent mana obligations.
    pub(super) fn has_independent_return(
        &self,
        sources: &[ManaSource],
        profile: BoardArithmeticProfile,
    ) -> bool {
        self.tapped_return.is_some()
            && self.game.state.suspended_decision.is_none()
            && !self.needs_coupled_mana(sources, profile)
            && self.tapped_return_holds(self.game, |id| {
                !sources
                    .iter()
                    .flat_map(ManaSource::departures)
                    .any(|leaving| leaving == id)
            })
    }

    /// Each remaining producer has one fixed output and consumes only
    /// its own tap. Any one can go first, including a tap for surplus mana.
    /// Keep native search for witnesses, nested costs and counter debts.
    pub(super) fn time_taps_payable(
        &self,
        model: &PaymentModel,
        pool: &Mana,
        obligations: &[Obligation],
        candidate: Option<&PaymentCandidate>,
    ) -> Option<bool> {
        if !model.scan?.independent_time_taps
            || self.ordered_taps
            || self.mana_abilities_closed
            || self.has_auxiliary_costs_or_sources()
            || self.game.life_to_mana_permission(self.player).is_some()
            || self.reservations.iter().any(|r| !r.taps())
        {
            return None;
        }
        let cost = match obligations {
            [] => None,
            [Obligation::Pay {
                cost,
                taps: Taps::None,
            }] if !cost.has_phyrexian() && model.life_colors == 0 => Some(cost),
            _ => return None,
        };
        let mut decisions = self
            .game
            .state
            .suspended_decision
            .iter()
            .flat_map(|s| s.decisions());
        let mut total = pool.clone();
        // The tap and its counter removal have already happened. Only a
        // plain output can be credited without another native transition.
        let mut found = match candidate {
            Some(PaymentCandidate::Mode(mode)) => {
                let Decision::ManaChoice {
                    choices,
                    production,
                    ..
                } = decisions.next_back()?
                else {
                    return None;
                };
                if !production.is_plain_output() {
                    return None;
                }
                total.add(choices.get(*mode)?);
                true
            }
            Some(PaymentCandidate::Produce(..)) => false,
            None => true,
            _ => return None,
        };
        if !matches!(decisions.next_back(), None | Some(Decision::Payment(_)))
            || decisions.next_back().is_some()
        {
            return None;
        }
        for source in model.sources.iter() {
            let (kind, mana) = match (&source.fixed, source.abilities.as_slice()) {
                (Some(mana), []) => (ManaActivationKind::FixedTap, mana),
                (None, [ability]) => (ability.kind, &ability.outputs[0]),
                (None, []) => continue,
                _ => return None,
            };
            found |= matches!(candidate, Some(PaymentCandidate::Produce(id, k))
                if *id == source.permanent && *k == kind);
            total.add(mana);
        }
        found.then(|| cost.is_none_or(|cost| total.can_pay(cost)))
    }

    pub(super) fn payment_shortfall(
        &self,
        model: &PaymentModel<'_>,
        pool: &Mana,
        obligations: &[Obligation],
    ) -> bool {
        if self.hand.is_some() || self.game.state.suspended_decision.is_some()
            || self.game.life_to_mana_permission(self.player).is_some()
            // Pending production is absent from both the pool and remaining sources.
            || obligations.iter().any(|o| matches!(o, Obligation::Output { .. }))
        {
            return false;
        }
        // CR 601.2b, 602.2b. Announcements precede payment. Only a
        // payment can already have committed resources to production.
        if matches!(self.game.pending_choice, Some(PendingChoice::Pay { .. })) {
            return false;
        }
        let sources = &model.sources;
        if self.game.pending_choice.is_none() {
            if let [Obligation::Helped(helped)] = obligations {
                if self.waterbend_shortfall(sources, pool, helped) {
                    return true;
                }
            }
        }
        if model.land_outputs().is_some() {
            return self.land_shortfall(self.game, model, pool, obligations);
        }
        obligations.iter().any(|obligation| match obligation {
            Obligation::Pay {
                cost,
                taps: Taps::None,
            } => {
                Self::net_shortfall(sources, pool, cost)
                    || Self::color_shortfall(sources, pool, cost)
            }
            Obligation::Helped(helped) if !helped.permissions.help.convoke => {
                Self::color_shortfall(sources, pool, &helped.cost)
            }
            _ => false,
        }) && self.fixed_sources(self.game, Self::fixed_mana_ability)
    }

    /// Bound each subset of mandatory pips independently. A City of Brass
    /// offers five types, but sacrificing it can pay only one of {W}{U}{G}.
    fn land_shortfall(
        &self,
        game: &Game,
        model: &PaymentModel<'_>,
        pool: &Mana,
        obligations: &[Obligation],
    ) -> bool {
        let Some(cost) = Obligation::mana_only(obligations) else {
            return false;
        };
        let sources = &model.sources;
        game.state.suspended_decision.is_none()
            && (Self::net_shortfall(sources, pool, cost)
                || Self::color_shortfall(sources, pool, cost))
            && self.land_supply(game, model).is_some()
    }

    /// Only a nonland outlet can repeat here. Every other producer spends
    /// its own tap. In particular a land-type supplier can neither be chosen
    /// as a land nor leave through its own cost or last-counter suffix.
    fn land_supply(&self, game: &Game, model: &PaymentModel) -> Option<LandSupply> {
        use crate::state::card::{StaticAbility, StaticScope};
        use Modification::{AddSubtypes, CantCast, CantCastMoreThan, RemoveTypes};

        if self.has_auxiliary_costs_or_sources()
            || model.life_colors != 0
            || game.life_to_mana_permission(self.player).is_some()
            || game.functioning_command_objects(None).next().is_some()
            || !game.state.delayed_triggers.is_empty()
            || !game.state.effects.is_empty()
        {
            return None;
        }
        let board = game.layer_board();
        let mut profile = PaymentProfileBuilder::default();
        let mut supply = LandSupply::Independent;
        for (id, view) in board.iter() {
            let permanent = game.live_permanent(id);
            let object = game.copiable_printed(permanent.object);
            if !object.triggered_mana_abilities.is_empty()
                || !view.triggered_mana_abilities.is_empty()
            {
                return None;
            }
            for replacement in &object.replacement_effects {
                profile.add_replacement(replacement);
            }
            // CR 610.3. A linked card can return during payment only if
            // the source leaves. Check that source like a land-type supplier.
            let mut must_stay =
                game.state.exile_links.iter().any(|link| {
                    link.source == permanent.object && link.returns_when_source_leaves()
                });
            // Inspect underlying rules too. A suppressed grant or an ability
            // removal must not become active after a sacrifice.
            for ability in &object.statics {
                match ability {
                    // CR 601.2e-g. Casting legality is settled before payment.
                    StaticAbility::PlayerHas { modification, .. }
                        if matches!(
                            modification.as_ref(),
                            CantCast(_) | CantCastMoreThan { .. }
                        ) => {}
                    // Bestow and impending cannot make this nonland a payer.
                    StaticAbility::Continuous(effect)
                        if effect.scope == StaticScope::This
                            && !object.types.is_land()
                            && !view.is_land()
                            && view.activated_abilities.is_empty()
                            && effect
                                .modifications
                                .iter()
                                .all(|m| matches!(m, RemoveTypes(_) | AddSubtypes(_))) => {}
                    StaticAbility::SetsLandType(set) => {
                        if set.condition.is_some() || !set.predicate.only_type_line_and_colors() {
                            return None;
                        }
                        must_stay = true;
                    }
                    _ => profile.add_static(ability),
                }
            }
            if permanent.controller != self.player {
                continue;
            }
            if must_stay && view.is_land() {
                return None;
            }
            if view.is_land() && !view.triggered_abilities.is_empty() {
                // Ordinary triggers wait until priority. Keep their sources
                // distinct even though the trigger cannot fund this payment.
                supply = LandSupply::UpperBound;
            }
            for activation in &view.activated_abilities {
                let a = &activation.ability;
                let Some((output, suffix)) = a.mana_parts() else {
                    continue;
                };
                if (must_stay && (a.source_departure().is_some() || !suffix.is_empty()))
                    || !a.restrictions.is_none()
                    || !a.cost_modifications.is_empty()
                    || a.mana_cost.x != 0
                    || a.mana_cost.mana_value != 0
                {
                    return None;
                }
                match output {
                    Effect::AddManaOfType {
                        of: ManaTypeSource::PaidCouldProduce,
                    } if !view.is_land()
                        && suffix.is_empty()
                        && matches!(a.costs.as_slice(), [PaymentCost::Sacrifice(s)]
                                if s.count == 1 && s.predicate == CardPredicate::land()
                                    && !s.attached_to_source) => {}
                    Effect::AddManaOfType {
                        of: ManaTypeSource::CouldProduce(predicate),
                    } if predicate.only_type_line_and_colors()
                        && suffix.is_empty()
                        && a.taps_source()
                        && a.costs.len() == 1 =>
                    {
                        supply = LandSupply::UpperBound;
                    }
                    _ if Self::fixed_mana_ability(a) => {
                        if a.costs.len() != 1 || !suffix.is_empty() {
                            supply = LandSupply::UpperBound;
                        }
                    }
                    _ => return None,
                }
            }
        }
        profile.allows_independent_taps().then_some(supply)
    }

    /// CR 601.2g-h. On a fixed board each tap can fund at most one mode.
    /// A filter spends its input even when another filter produced it.
    /// Count restricted mana too, since only a shortfall proves anything.
    pub(super) fn net_shortfall(sources: &[ManaSource], pool: &Mana, cost: &ManaCost) -> bool {
        Self::tap_shortfall(sources, pool, cost, false, ManaActivation::max_net)
    }

    fn tap_shortfall(
        sources: &[ManaSource],
        pool: &Mana,
        cost: &ManaCost,
        helped: bool,
        net: impl Fn(&ManaActivation) -> u64,
    ) -> bool {
        let owed = u64::from(cost.mana_value.saturating_sub(cost.phyrexian_pips()));
        let mut supply = u64::from(pool.total());
        for source in sources {
            if supply >= owed {
                return false;
            }
            let fixed = source
                .fixed
                .as_ref()
                .map_or(0, |mana| u64::from(mana.total()));
            supply += source.supply(
                ManaTypeSet::ANY,
                fixed.max(u64::from(helped && source.keyword)),
                &net,
            );
        }
        supply < owed
    }

    fn fixed_mana_ability(ability: &ActivatedAbilityDefinition) -> bool {
        let Some((output, suffix)) = ability.mana_parts() else {
            return true;
        };
        // Entry choices and fixed-size combinations are concrete in the source scan.
        let fixed_output = !ability.has_dynamic_mana_output()
            || matches!(
                output,
                Effect::AddManaOfType {
                    of: ManaTypeSource::LastNoted
                } | Effect::AddManaCombination {
                    amount: EffectValue::Fixed(_),
                    ..
                } | Effect::AddOneColorManaValue {
                    amount: EffectValue::Fixed(_),
                    ..
                }
            );
        let safe_suffix = is_payment_inert_mana_suffix(suffix)
            || matches!(
                suffix,
                [Effect::LoseLife { .. } | Effect::DealDamage { .. } | Effect::GainLife { .. }]
            );

        // Removing this source's counters and sacrificing it after the tap
        // can only remove supply. fixed_sources excludes returns, replacement
        // effects on those actions and rules that could unlock another tap.
        let sacrifices_self = matches!(suffix,
            [Effect::If { then, otherwise, .. }] if otherwise.is_empty()
                && matches!(then.as_slice(), [Effect::Sacrifice { what: ObjectSelector::This, .. }])
        );
        fixed_output
            && (safe_suffix || sacrifices_self)
            && ability.taps_source()
            && ability.restrictions.condition.is_none()
            && ability.cost_modifications.is_empty()
            && ability.costs.iter().all(|cost| {
                matches!(
                    cost,
                    PaymentCost::Life(_)
                        | PaymentCost::RemoveCounters {
                            from: ObjectSelector::This,
                            ..
                        }
                        | PaymentCost::Object {
                            what: ObjectSelector::This,
                            how: How::Tapped | How::Sacrificed
                        }
                )
            })
    }

    /// CR 601.2g-h, 702.66a, 702.126a, 701.67. Delve, improvise and
    /// waterbend pay only generic mana. Give each tap its best output in
    /// each subset of mandatory pips (one Treasure cannot pay {U}{R}).
    /// Count even restricted mana and ignore optional pips and other bills.
    fn color_shortfall(sources: &[ManaSource], pool: &Mana, cost: &ManaCost) -> bool {
        let mut kinds = ManaTypeSet::EMPTY;
        for kind in ManaTypeSet::ANY.iter() {
            if cost.cost[kind] != 0 {
                kinds.insert(ManaTypeSet::bit(kind));
            }
        }
        kinds.nonempty_subsets().any(|set| {
            let count = |mana: &Mana| -> u64 {
                mana.amounts_by_class()
                    .filter(|(class, _)| {
                        cost.purpose
                            .admits(class.and_then(|c| c.restriction.as_ref()), false)
                    })
                    .map(|(_, amounts)| set.iter().map(|i| u64::from(amounts[i])).sum::<u64>())
                    .sum()
            };
            let owed = set.iter().map(|i| u64::from(cost.cost[i])).sum::<u64>();
            let supply = count(pool)
                + sources
                    .iter()
                    .map(|source| {
                        source.supply(set, source.fixed.as_ref().map_or(0, count), |a| {
                            a.outputs.iter().map(count).max().unwrap_or(0)
                        })
                    })
                    .sum::<u64>();
            supply < owed
        })
    }

    /// A fixed mana tap and a waterbend tap spend the same permanent. Their
    /// maximum bounds its contribution only if payment cannot open new supply.
    fn waterbend_shortfall(
        &self,
        sources: &[ManaSource],
        pool: &Mana,
        helped: &HelpedCost,
    ) -> bool {
        let cost = &helped.cost;
        if helped.permissions.waterbend == 0
            || helped.permissions.help.keyworded()
            || cost.generic_requirement() != cost.mana_value
        {
            return false;
        }
        let supply = u64::from(pool.usable_total(cost))
            + sources
                .iter()
                .map(|source| u64::from(source.direct_tap(cost, Taps::Any).worth()))
                .sum::<u64>();
        supply < u64::from(cost.generic_requirement())
            && self.fixed_sources(self.game, |ability| ability.mana_parts().is_none())
    }

    /// Inspect the underlying rules on both seats, including grants and mana
    /// abilities that are inactive now. Each permitted static leaves mana
    /// production, control and the set of eligible taps unchanged during payment.
    fn fixed_sources(
        &self,
        game: &Game,
        allows: impl Fn(&ActivatedAbilityDefinition) -> bool,
    ) -> bool {
        if game.functioning_command_objects(None).next().is_some()
            || !game.state.delayed_triggers.is_empty()
            || game
                .state
                .exile_links
                .iter()
                .any(|link| link.returns_when_source_leaves())
        {
            return false;
        }
        let mut profile = PaymentProfileBuilder::default();
        for effect in game.state.effects.iter() {
            profile.add_static_modification(&effect.modification);
        }
        for permanent in game.state.permanents.iter().flatten() {
            let object = &game.state[permanent.object];
            if !object.triggered_mana_abilities.is_empty()
                || permanent.controller == self.player
                    && !object.activated_abilities.iter().all(&allows)
            {
                return false;
            }
            for replacement in &object.replacement_effects {
                profile.add_replacement(replacement);
            }
            for ability in &object.statics {
                profile.add_static(ability);
            }
        }
        profile.allows_independent_taps()
    }

    /// A fixed output that covers the last bill needs no future sources.
    /// After candidate eligibility, even losing the producer or metalcraft
    /// cannot change that output. Leave replacement orders to native search.
    pub(super) fn choice_funds_payment(&self, pool: &Mana, obligations: &[Obligation]) -> bool {
        let [Obligation::Choose(choice), Obligation::Pay { cost: fee, .. }, Obligation::Output { .. }, rest @ ..] =
            obligations
        else {
            return false;
        };
        if choice.remaining != 1
            || !matches!(choice.how, How::Sacrificed | How::Tapped)
            || fee.mana_value != 0
            || self.has_auxiliary_costs_or_sources()
        {
            return false;
        }
        let Some(Decision::ManaUpfront { activation, .. }) = self
            .game
            .state
            .suspended_decision
            .as_ref()
            .map(|s| &s.decision)
        else {
            return false;
        };
        let Effect::AddMana {
            mana,
            amount: EffectValue::Fixed(1),
            until_end_of_combat: false,
        } = &activation.output
        else {
            return false;
        };
        if activation.chooses_graveyard()
            || activation.tap_source
            || activation.life.amount != 0
            || !activation.suffix.is_empty()
            || activation.source_departure.is_some()
            || activation.add_counters.is_some()
            || activation.remove_counters.is_some()
            || self.game.with_layer_board(|b| {
                b.arithmetic
                    .flags
                    .has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)
            })
        {
            return false;
        }
        match rest {
            [] => true,
            [Obligation::Pay {
                cost,
                taps: Taps::None,
            }] => {
                let mut funded = pool.clone();
                funded.add(mana);
                funded.can_pay(cost)
            }
            _ => false,
        }
    }

    pub(super) fn evidence_by_value(&self, game: &Game) -> bool {
        !game
            .layer_board()
            .arithmetic
            .reads
            .facts
            .has(FactMask::GRAVEYARD)
            && self.graveyard.as_ref().is_none_or(|cost| {
                !cost.excluded.is_some_and(|id| {
                    game.state
                        .zones
                        .contains(id, ZoneType::Graveyard, self.player)
                }) && match &cost.need {
                    GraveyardExileNeed::Count { predicate, .. } => predicate.is_default(),
                    GraveyardExileNeed::Evidence { .. } => true,
                }
            })
    }

    pub(super) fn search(
        &self,
        pool: Mana,
        mut obligations: Vec<Obligation>,
        policy: SourcePolicy,
        candidate: Option<PaymentCandidate>,
        mode: SearchMode,
    ) -> Option<Vec<PaymentStep>> {
        #[cfg(test)]
        {
            self.game.payment_cache.borrow_mut().coupled.searches += 1;
        }
        let mut fork = fork_for_payment(self.game);
        fork.pending_choice = None;
        let native = self.game.native_mana_obligations(self.player);
        if obligations.starts_with(&native) {
            obligations.drain(..native.len());
        }
        if policy == SourcePolicy::FixedOnly
            && obligations
                .iter()
                .any(|obligation| matches!(obligation, Obligation::Helped(_)))
        {
            obligations = obligations
                .into_iter()
                .flat_map(|obligation| match obligation {
                    Obligation::Helped(helped) => {
                        Obligation::mana_and_life(&helped.cost, helped.life)
                    }
                    other => vec![other],
                })
                .collect();
        }
        if !matches!(
            fork.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(
                Decision::ManaChoice { .. }
                    | Decision::ManaUpfront { .. }
                    | Decision::OrderReplacement { .. }
                    | Decision::ManaSpend { .. }
            )
        ) && !fork
            .state
            .suspended_decision
            .as_ref()
            .is_some_and(SuspendedResolution::selecting_mana_exile)
        {
            *fork.state.suspended_decision_mut() = None;
        }
        if pool != fork.pooled_mana(self.player) {
            let current = fork.state.mana_pool_mut(self.player);
            *current = ManaPool::default();
            current.add(&pool, None);
        }
        let automatic_prefix = policy == SourcePolicy::AutomaticPrefix;
        let mut search = CoupledSearch {
            payment: self,
            mode,
            policy: if automatic_prefix {
                SourcePolicy::All
            } else {
                policy
            },
            prefix_taps: None,
            reserved_graveyard: self.game.reserved_graveyard_exiles(),
            failed: CoupledMemoTable::with_hand(self.hand.is_some()),
        };
        if automatic_prefix {
            // A tap can change later outputs, so the frozen supply cannot
            // bound the shortfall. Try the fewest exact taps before the fee.
            let taps = fork.iter_battlefield_permanents(self.player).count();
            return (0..=taps).find_map(|budget| {
                search.prefix_taps = Some(budget);
                search.visit(fork_for_payment(&fork), &obligations, None)
            });
        }
        match candidate {
            Some(step) => search.after(fork, &obligations, step),
            None => search.visit(fork, &obligations, None),
        }
    }
}

fn upfront_mutates(
    game: &Game,
    profile: BoardArithmeticProfile,
    help: Help,
    decision: &Decision,
) -> bool {
    let Decision::ManaUpfront {
        player,
        permanent,
        activation,
        ..
    } = decision
    else {
        return false;
    };
    let Some(source) = game.state.permanents[*permanent].as_ref() else {
        return true;
    };
    let departs = activation.source_departure.is_some()
        || super::suffix_sacrifices_source(&activation.suffix);
    let facts = ActivationFacts {
        funded_tap_cost: activation.tap_cost.is_some() && activation.mana_cost.mana_value > 0,
        discards_hand: activation.discard_hand,
        counters: activation.add_counters.is_some() || activation.remove_counters.is_some(),
        life: activation.life.amount > 0
            || activation.mana_cost.has_phyrexian()
            || !super::is_payment_inert_mana_suffix(&activation.suffix),
        sacrifices: departs || activation.sacrifice.is_some(),
        announces_x: activation.needs_x() || activation.announced_x.is_some(),
        paid_output: activation
            .output
            .context_reads()
            .reads(ContextMask::PAID_COST),
        collect_evidence: activation.collect_evidence.is_some(),
        forage: activation.forage,
        // A chosen sacrifice may take any candidate's rules with it.
        rule_source: activation.sacrifice.is_some()
            || departs && game.supplies_payment_rules(source.object, &game.layer_view(*permanent)),
        read_source: departs
            && game.with_layer_board(|board| game.mana_departure_reads(board, *player, *permanent)),
        ..Default::default()
    };
    profile.activation_mutates(facts, help)
        || game
            .mana_suffix_life_delta(*player, source.object, &activation.suffix)
            .is_none()
}

mod memo;
use memo::CoupledMemoTable;

/// A graveyard-shortfall witness can sacrifice a chain of mana sources.
/// Retain each parent so its first output can consume the activation fork.
#[derive(Clone, Copy)]
struct ManaProducer<'a> {
    before: &'a Game,
    permanent: PermanentId,
    ability: usize,
}

impl ManaProducer<'_> {
    fn begin(self, player: PlayerId) -> Game {
        let mut game = fork_for_payment(self.before);
        game.begin_mana_activation(player, self.permanent, self.ability);
        game
    }

    /// Re-enter the output choice reached directly by paying a zero mana fee.
    fn output_choice(self, player: PlayerId) -> Option<Game> {
        let mut game = self.begin(player);
        let caller = game.state.suspended_decision_mut().take()?;
        complete_upfront(&mut game, caller)?;
        Some(game)
    }
}

struct CoupledSearch<'a, 'game> {
    mode: SearchMode,
    payment: &'a CoupledPayment<'game>,
    policy: SourcePolicy,
    /// Remaining exact taps before the initial fee. Its callers may use
    /// any legal production once that fee is spent.
    prefix_taps: Option<usize>,
    /// Graveyard cards already reserved for exile on the announced payment,
    /// plus a candidate delve card being probed.
    reserved_graveyard: Vec<ObjectId>,
    failed: CoupledMemoTable,
}

impl ManaSource {
    /// Tapping and sacrificing are separate resources. Counting the same
    /// land for more than one outlet overestimates supply, which is safe.
    fn supply(
        &self,
        set: ManaTypeSet,
        mut tap: u64,
        output: impl Fn(&ManaActivation) -> u64,
    ) -> u64 {
        let mut sacrifices = 0;
        for ability in &self.abilities {
            if let Some(lands) = &ability.repeat_outputs {
                sacrifices += lands
                    .values()
                    .filter(|types| !types.intersection(set).is_empty())
                    .count() as u64;
            } else {
                tap = tap.max(output(ability));
            }
        }
        tap + sacrifices
    }

    /// On a fork the next step can change a land's type or restore a suppressed
    /// static. Entry turn, summoning sickness and static timestamps still matter.
    pub(super) fn same_transition_state(&self, game: &Game, other: &Self) -> bool {
        let a = game.live_permanent(other.permanent);
        let b = game.live_permanent(self.permanent);
        let turn = game.state.turn.turn_number;
        a.without_continuous_control == b.without_continuous_control
            && a.entered_this_turn(turn) == b.entered_this_turn(turn)
            && game.copiable_printed(self.object).statics.is_empty()
    }
}

impl<V: Copy, K: Copy + Eq> SourceClassCache<'_, V, K> {
    /// Only the current bill can observe these transitions. Held objects,
    /// auxiliary costs and reflective readers keep the full identity check.
    pub(super) fn share_land_transitions(&mut self, game: &Game, payment: &CoupledPayment) {
        let Some(lands) = self.model.land_outputs() else {
            return;
        };
        if !payment.reservations.is_empty() || !self.extra.is_empty() {
            return;
        }
        let mut bills = self.obligations;
        if game.state.suspended_decision.is_some() {
            if !game.choosing_land_for_mana() {
                return;
            }
            // The manual menu includes the activation prefix. Search has already consumed it.
            if let [Obligation::Choose(_), Obligation::Pay { .. }, Obligation::Output { .. }, rest @ ..] =
                bills
            {
                bills = rest;
            }
        }
        if !bills.is_empty() && Obligation::mana_only(bills).is_none() {
            return;
        }
        if payment.land_supply(game, self.model) == Some(LandSupply::Independent) {
            self.land_outputs = Some(lands);
        }
    }

    fn transition(&mut self, game: &Game, index: usize, key: K) -> Option<V> {
        let lands = self.land_outputs;
        self.get_matching(index, key, |_, other, source| {
            if let Some(lands) = lands {
                if let (Some(a), Some(b)) =
                    (lands.get(&other.permanent), lands.get(&source.permanent))
                {
                    return a == b;
                }
            }
            source.same_transition_state(game, other)
                && game.interchangeable_permanents(other.permanent, source.permanent)
        })
    }
}

impl<K: Copy + Eq> SourceClassCache<'_, bool, K> {
    /// Share the feasibility probe within a menu, keeping each source's action.
    pub(super) fn transition_payable(
        &mut self,
        game: &Game,
        index: usize,
        key: K,
        probe: impl Fn() -> bool,
    ) -> bool {
        if let Some(payable) = self.transition(game, index, key) {
            debug_assert_eq!(payable, probe());
            return payable;
        }
        let payable = probe();
        self.insert(index, key, payable);
        payable
    }
}

impl SourceClassCache<'_, (), ()> {
    fn first_transition(&mut self, game: &Game, index: usize) -> bool {
        if self.transition(game, index, ()).is_some() {
            return false;
        }
        self.insert(index, (), ());
        true
    }
}

impl CoupledSearch<'_, '_> {
    fn tapped_return_reachable(
        &self,
        game: &Game,
        model: &PaymentModel<'_>,
        profile: BoardArithmeticProfile,
        obligations: &[Obligation],
    ) -> bool {
        // When a payment can alter characteristics or create permanents,
        // the current creature set is not a bound on the search.
        if profile.flags.has(PaymentMask::WRITES_NON_PT)
            || model
                .sources
                .iter()
                .flat_map(|source| &source.abilities)
                .any(|ability| ability.facts.unverified_suffix)
        {
            return true;
        }
        let leaves = self.payment.leaves(game);
        let returnable_after_tap = |id| {
            !leaves(id)
                && game.permanent_is_battlefield_creature(id)
                && !game.live_permanent(id).tapped
        };
        let can_help = |source: &ManaSource| match obligations.first() {
            Some(Obligation::Helped(helped)) if source.waterbend => !game
                .tap_payments(&helped.cost, helped.permissions, source.permanent)
                .is_empty(),
            _ => false,
        };
        model.sources.iter().any(|source| {
            let taps_creature = source.untapped && returnable_after_tap(source.permanent);
            if taps_creature && (source.fixed.is_some() || can_help(source)) {
                return true;
            }
            source.abilities.iter().any(|ability| {
                let source_stays = ability.source_departure.is_none();
                taps_creature && ability.tap_source && source_stays
                    || tapped_by_cost(ability).is_some_and(|chosen| {
                        chosen.candidates.iter().any(|&id| {
                            (source_stays || id != source.permanent) && returnable_after_tap(id)
                        })
                    })
            })
        })
    }

    /// Whether the cost's graveyard exiles, paid after its mana, can be.
    fn graveyard_holds(&self, game: &Game) -> bool {
        self.payment.graveyard.as_ref().is_none_or(|need| {
            game.graveyard_shortfall_excluding(self.payment.player, need, &self.reserved_graveyard)
                == 0
        })
    }

    /// Whether remaining mana activations can still put enough cards into
    /// `player`'s graveyard to meet a pending graveyard-exile cost (CR 111.7).
    fn graveyard_reachable(&self, game: &Game, model: &PaymentModel<'_>) -> bool {
        let Some(need) = &self.payment.graveyard else {
            return true;
        };
        let player = self.payment.player;
        let shortfall = game.graveyard_shortfall_excluding(player, need, &self.reserved_graveyard);
        if shortfall == 0 {
            return true;
        }
        let mut potential = 0usize;
        for source in model.sources.iter() {
            let mut sacrifices_self = false;
            for ability in &source.abilities {
                if ability.facts.unverified_suffix
                    || ability.facts.forage
                    || ability
                        .chosen
                        .as_ref()
                        .is_some_and(|c| c.how == How::Sacrificed)
                {
                    return true;
                }
                sacrifices_self |= ability.facts.sacrifices;
            }
            if sacrifices_self {
                let object = &game.state[source.object];
                if object.is_card() && object.owner == player {
                    match &need.need {
                        GraveyardExileNeed::Count { .. } => {
                            // A melded permanent separates into two cards in the graveyard.
                            potential += 2;
                        }
                        // A physical card's graveyard mana value can differ from its
                        // battlefield value (meld, copy, face-down), so let each
                        // simulated end state's `graveyard_holds` decide exactly.
                        GraveyardExileNeed::Evidence { .. } => return true,
                    }
                }
            }
        }
        potential >= shortfall
    }

    fn after(
        &mut self,
        mut game: Game,
        obligations: &[Obligation],
        candidate: PaymentCandidate,
    ) -> Option<Vec<PaymentStep>> {
        if game.is_game_over() {
            return None;
        }
        let player = self.payment.player;
        let mut obligations = Cow::Borrowed(obligations);
        match candidate {
            PaymentCandidate::ActivateCard(object, index) => {
                let mana = game.hand_mana_output(player, object, index)?;
                game.exile_for_hand_mana(player, object, &mana).ok()?;
            }
            PaymentCandidate::Produce(permanent, ManaActivationKind::Activated(ability)) => {
                game.begin_mana_activation(player, permanent, ability);
            }
            PaymentCandidate::Produce(permanent, ManaActivationKind::FixedTap) => {
                game.produce_fixed_tap(player, permanent).ok()?;
            }
            PaymentCandidate::ManaExile(object) => {
                let caller = game.state.suspended_decision_mut().take()?;
                game.apply_card_selection(caller, object).ok()?;
            }
            PaymentCandidate::EvidenceCard(object) => game
                .apply_mana_evidence(&Action::SelectCard { player, object })
                .ok()?,
            PaymentCandidate::ForageObject(object) => {
                upfront_payable(&game, game.state.suspended_decision.as_ref()?)?;
                game.apply_mana_forage(object).ok()?;
            }
            PaymentCandidate::PayEvidence => {
                upfront_payable(&game, game.state.suspended_decision.as_ref()?)?;
                game.apply_mana_evidence(&Action::PayCost { player }).ok()?;
            }
            PaymentCandidate::Chosen(permanent) => {
                game.apply_mana_cost_choice(permanent);
            }
            PaymentCandidate::HelpTap(permanent, payment) => {
                let Some(Obligation::Helped(helped)) = obligations.to_mut().first_mut() else {
                    return None;
                };
                game.tap_permanent(permanent, false, None);
                helped.permissions = helped.permissions.after_tap(payment);
                helped.pay_tap(payment);
            }
            PaymentCandidate::DelveExile(object) => {
                let Some(Obligation::Helped(helped)) = obligations.to_mut().first_mut() else {
                    return None;
                };
                if helped.cost.generic_requirement() == 0 {
                    return None;
                }
                if !self.reserved_graveyard.contains(&object) {
                    self.reserved_graveyard.push(object);
                }
                helped.permissions = helped.permissions.after_cost_paid();
                helped.pay_pip(Color::Generic);
            }
            PaymentCandidate::PayLifeToAddMana => game.pay_life_to_add_mana(player).ok()?,
            PaymentCandidate::PayLife(payment) => {
                if let Some(SuspendedResolution {
                    decision: Decision::ManaUpfront { activation, .. },
                    ..
                }) = game.state.suspended_decision_mut().as_mut()
                {
                    activation.substitute_life(payment);
                } else {
                    obligations = Cow::Owned(PaymentModel::substitute_life(&obligations, payment));
                }
            }
            PaymentCandidate::Mode(mode)
                if matches!(
                    game.state.suspended_decision.as_ref().map(|s| &s.decision),
                    Some(Decision::ManaUpfront { .. })
                ) =>
            {
                game.apply_mana_upfront_x(mode).ok()?;
            }
            PaymentCandidate::Mode(mode) => {
                let caller = game.state.suspended_decision_mut().take()?;
                match caller.decision {
                    Decision::ManaChoice { .. } => {
                        game.apply_mana_choice(caller, mode).ok()?;
                    }
                    Decision::OrderReplacement { .. } => {
                        game.apply_replacement_order(caller, mode).ok()?;
                    }
                    _ => return None,
                }
            }
            PaymentCandidate::Spend(choice) => {
                let caller = game.state.suspended_decision_mut().take()?;
                let Decision::ManaSpend {
                    cost, completion, ..
                } = caller.decision
                else {
                    return None;
                };
                game.spend_mana_unit(player, &choice, &cost);
                return self.spend(&mut Some(game), &choice.remaining, |search, input| {
                    if let SpendCompletion::Upfront(activation) = completion.as_ref() {
                        complete_upfront(
                            input.as_mut()?,
                            SuspendedResolution {
                                execution: caller.execution.clone(),
                                decision: (**activation).clone(),
                            },
                        )?;
                    }
                    search.visit_board(input, &obligations, None)
                });
            }
        }
        self.visit(game, &obligations, None)
    }

    fn visit(
        &mut self,
        game: Game,
        obligations: &[Obligation],
        producer: Option<&ManaProducer<'_>>,
    ) -> Option<Vec<PaymentStep>> {
        self.visit_board(&mut Some(game), obligations, producer)
    }

    fn visit_board(
        &mut self,
        input: &mut Option<Game>,
        obligations: &[Obligation],
        producer: Option<&ManaProducer<'_>>,
    ) -> Option<Vec<PaymentStep>> {
        let game = input.as_mut()?;
        if game.is_game_over() {
            return None;
        }
        if matches!(
            game.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::Payment(_))
        ) {
            *game.state.suspended_decision_mut() = None;
        }
        // A mana ability can remove a grant. Key the memo and expand the
        // board with the same permissions, preserving the receipt and stage.
        let help = self.payment.help.live(game, self.payment.player);
        let mut current = Cow::Borrowed(obligations);
        if matches!(obligations.first(), Some(Obligation::Helped(cost)) if cost.permissions.help != help)
        {
            if let Obligation::Helped(cost) = &mut current.to_mut()[0] {
                cost.permissions.help = help;
            }
        }
        let obligations = current.as_ref();
        let prefix = self.prefix_taps;
        let Some(hash) = self
            .failed
            .miss(game, self.payment.player, obligations, prefix)
        else {
            #[cfg(test)]
            {
                self.payment
                    .game
                    .payment_cache
                    .borrow_mut()
                    .coupled
                    .memo_hits += 1;
            }
            return None;
        };
        #[cfg(test)]
        {
            self.payment.game.payment_cache.borrow_mut().coupled.states += 1;
        }
        let result = self.expand(input, obligations, producer, help);
        if result.is_none() {
            if let Some(game) = input.as_ref() {
                self.failed
                    .record(hash, game, self.payment.player, obligations, prefix);
            }
        }
        result
    }

    /// CR 601.2g-h, 605.3b. A suspended producer cannot pay its own fee.
    /// Bound only the innermost unpaid bill, never the caller waiting for
    /// that output. A tap used for convoke cannot also produce mana.
    fn residual_shortfall(
        &self,
        game: &Game,
        model: &PaymentModel<'_>,
        pool: &Mana,
        obligations: &[Obligation],
    ) -> bool {
        if model.land_outputs().is_some() {
            return self.payment.land_shortfall(game, model, pool, obligations);
        }
        let (cost, helped) = match game.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::ManaUpfront { activation, .. }) => (&activation.mana_cost, false),
            Some(_) => return false,
            None => match obligations {
                [Obligation::Pay {
                    cost,
                    taps: Taps::None,
                }] => (cost, false),
                [Obligation::Helped(h)]
                    if h.permissions.help.delve.is_none() && h.permissions.waterbend == 0 =>
                {
                    (&h.cost, true)
                }
                _ => return false,
            },
        };
        if model.life_colors != 0
            || self.payment.hand.is_some()
            || !CoupledPayment::tap_shortfall(&model.sources, pool, cost, helped, |ability| {
                if ability.facts.announces_x {
                    0
                } else {
                    ability.max_net()
                }
            })
        {
            return false;
        }
        let player = self.payment.player;
        let board = game.layer_board();
        if game.life_to_mana_permission(player).is_some()
            || !board.play_rules[player.0]
                .activation_cost_modifiers
                .is_empty()
            || model
                .sources
                .iter()
                .flat_map(|s| &s.abilities)
                .any(|a| !a.tap_source && a.max_net() > 0)
        {
            return false;
        }
        // Only unmodified X-for-X filters justify the zero net assumed
        // above. They still need to fund their entire announced fee.
        self.payment.fixed_sources(game, |ability| {
            let Some((_, suffix)) = ability.mana_parts() else {
                return true;
            };
            if ability.restrictions.power_up
                || !ability.cost_modifications.is_empty()
                || ability.restrictions.condition.is_some()
            {
                return false;
            }
            if ability.mana_cost.x > 0 {
                return ability.mana_cost.x == 1
                    && suffix.is_empty()
                    && Game::unmodified_x_filter(&board, player, ability)
                    && ability.costs.iter().all(|cost| {
                        matches!(
                            cost,
                            PaymentCost::Object {
                                what: ObjectSelector::This,
                                how: How::Tapped | How::Sacrificed
                            }
                        )
                    });
            }
            if CoupledPayment::fixed_mana_ability(ability) {
                return true;
            }
            // A fee-only filter need not tap. A subtype sacrifice can
            // lose candidates but cannot gain any on this fixed board.
            // Count the victim's own tap too, even if it will leave.
            suffix.is_empty()
                && !ability.has_dynamic_mana_output()
                && (ability.costs.is_empty()
                    || ability.taps_source()
                        && ability.costs.iter().all(|cost| match cost {
                            PaymentCost::Object {
                                what: ObjectSelector::This,
                                how: How::Tapped,
                            } => true,
                            PaymentCost::Sacrifice(s) => s.predicate.sole_subtype().is_some(),
                            _ => false,
                        }))
        })
    }

    /// After mana abilities close (CR 601.2g-h), waterbend taps are the only
    /// supply left: each eligible permanent pays at most {1}, no more than
    /// the announced waterbend part. Short of the generic cost, no tap order
    /// can pay it, so the search need not try subsets of helpers.
    fn closed_waterbend_shortfall(
        &self,
        model: &PaymentModel<'_>,
        profile: BoardArithmeticProfile,
        pool: &Mana,
        obligations: &[Obligation],
    ) -> bool {
        let [Obligation::Helped(helped), ..] = obligations else {
            return false;
        };
        let cost = &helped.cost;
        // A tap can change a tapped-reading static's types, control or
        // abilities, so the helper count is not fixed.
        if profile.reads.facts.has(FactMask::TAPPED)
            && profile.flags.has(PaymentMask::WRITES_NON_PT)
        {
            return false;
        }
        if helped.permissions.stage.mana_abilities_open()
            || helped.permissions.waterbend == 0
            || helped.permissions.help.keyworded()
            || helped.life.amount > 0
            || LifePayment::available(cost, model.life_colors)
            || model
                .sources
                .iter()
                .any(|source| source.fixed.is_some() || !source.abilities.is_empty())
        {
            return false;
        }
        let eligible = model
            .sources
            .iter()
            .filter(|source| source.waterbend)
            .count();
        let taps = eligible
            .min(usize::from(helped.permissions.waterbend))
            .min(usize::from(cost.generic_requirement())) as u8;
        !pool.can_pay(&cost.reduced_generic(taps))
    }

    fn reserved_model<'a>(
        &self,
        game: &'a Game,
        obligations: &[Obligation],
        help: Help,
    ) -> (PaymentModel<'a>, BoardArithmeticProfile) {
        #[cfg(test)]
        {
            self.payment
                .game
                .payment_cache
                .borrow_mut()
                .coupled
                .source_models += 1;
        }
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::coupled_source_model();
        let mut model = PaymentModel::unreserved(game, self.payment.player);
        model.cache = None;
        for &reservation in &self.payment.reservations {
            model.reserve_source(reservation);
        }
        game.reserve_mana_upfronts(|reservation| model.reserve_source(reservation));
        game.mark_help_taps(&mut model, help);
        let profile = game.with_layer_board(|board| board.arithmetic);
        if self.payment.mana_abilities_closed
            || matches!(obligations.first(), Some(Obligation::Helped(helped))
                if !helped.permissions.stage.mana_abilities_open())
        {
            model.close_mana_abilities(
                game,
                profile,
                !self.payment.tapped_return_holds(game, |_| true),
            );
        }
        (model, profile)
    }

    fn expand(
        &mut self,
        input: &mut Option<Game>,
        obligations: &[Obligation],
        producer: Option<&ManaProducer<'_>>,
        help: Help,
    ) -> Option<Vec<PaymentStep>> {
        let player = self.payment.player;
        let game = input.as_ref()?;
        let pool = game.state.players[player.0].mana_pool.mana();
        // An earlier activation may have discarded or exiled a required card.
        if self.payment.hand.as_ref().is_some_and(|hand| {
            !crate::flow::payment::every_slot_fills(&hand.slots, |id| {
                game.state.zones.contains(id, ZoneType::Hand, player)
            })
        }) {
            return None;
        }
        let mut fee_purpose: &[SpendingContext] = &[];
        if let Some(suspended) = &game.state.suspended_decision {
            if self.prefix_taps.is_some()
                && !matches!(
                    suspended.decision,
                    Decision::ManaUpfront {
                        tap_remaining: 0,
                        departure_remaining: 0,
                        ..
                    }
                )
            {
                return None;
            }
            match &suspended.decision {
                decision @ Decision::SelectObjects { .. } if suspended.selecting_mana_exile() => {
                    let mut seen = FastHashSet::default();
                    let by_value = self.payment.evidence_by_value(game);
                    return game.available_selections(decision).find_map(|object| {
                        if self.reserved_graveyard.contains(&object)
                            || by_value && !seen.insert(game.object_mana_value(object))
                        {
                            return None;
                        }
                        self.after(
                            fork_for_payment(game),
                            obligations,
                            PaymentCandidate::ManaExile(object),
                        )
                    });
                }
                Decision::ManaChoice {
                    choices,
                    production,
                    ..
                } => {
                    if matches!(production, ManaProduction::Split { .. })
                        && obligations.is_empty()
                        && self.mode == SearchMode::Feasibility
                    {
                        return Some(Vec::new());
                    }
                    if self.policy == SourcePolicy::FixedOnly {
                        return None;
                    }
                    match self.split_payable(game, obligations, choices, production, help) {
                        Some(false) => return None,
                        Some(true) if self.mode == SearchMode::Feasibility => {
                            return Some(Vec::new())
                        }
                        _ => {}
                    }
                    // Try missing colors before activating more sources. Witnesses
                    // must keep the printed output order.
                    let modes = if self.mode == SearchMode::Feasibility {
                        feasibility_mana_outputs(
                            game,
                            player,
                            choices,
                            pool,
                            obligations,
                            production,
                        )
                    } else {
                        (0..choices.len()).collect()
                    };
                    return self.mana_output(input, obligations, modes, producer);
                }
                Decision::OrderReplacement {
                    candidates,
                    player: chooser,
                } => {
                    let mut modes = (0..candidates.len()).map(|mode| {
                        self.after(
                            fork_for_payment(game),
                            obligations,
                            PaymentCandidate::Mode(mode),
                        )
                    });
                    return if *chooser == player {
                        modes.flatten().next()
                    } else {
                        // An opponent remains free to choose any legal order.
                        let first = modes.next()??;
                        modes.all(|path| path.is_some()).then_some(first)
                    };
                }
                Decision::ManaUpfront {
                    permanent,
                    activation,
                    tap_remaining,
                    departure_remaining,
                    ..
                } => {
                    if activation.needs_x() {
                        if self.prefix_taps.is_some() {
                            return None;
                        }
                        let (model, _) = self.reserved_model(game, obligations, help);
                        return game.mana_x_range(player, &model).find_map(|mode| {
                            self.after(
                                fork_for_payment(game),
                                obligations,
                                PaymentCandidate::Mode(mode),
                            )
                            .map(|path| prepend(PaymentStep::Output(mode), path))
                        });
                    }
                    let choice = game
                        .upfront_object_costs(
                            player,
                            *permanent,
                            activation,
                            *tap_remaining,
                            *departure_remaining,
                        )
                        .next();
                    if let Some(choice) = choice {
                        let (model, _) = self.reserved_model(game, obligations, help);
                        return self.choose_object(game, obligations, &model, &choice);
                    }
                    if let Some(exiled) = suspended.decision.mana_forage_exiled() {
                        return self.forage(game, obligations, exiled);
                    }
                    if let Some(min) = suspended.decision.mana_evidence_threshold() {
                        return self.collect_evidence(game, obligations, activation, min);
                    }
                    if self.policy.allows_life() && self.prefix_taps.is_none() {
                        for payment in game.life_budget(player).substitutions(
                            &activation.mana_cost,
                            game.life_payment_colors(player),
                            activation.life.amount,
                        ) {
                            if let Some(path) = self.after(
                                fork_for_payment(game),
                                obligations,
                                PaymentCandidate::PayLife(payment),
                            ) {
                                return Some(prepend(PaymentStep::PayLife(payment), path));
                            }
                        }
                    }
                    if activation.mana_cost.mana_value == 0 || self.prefix_taps == Some(0) {
                        return self.fund_upfront(input, obligations, producer);
                    }
                    if pool.can_pay(&activation.mana_cost) {
                        if let Some(path) = self.fund_upfront(
                            &mut Some(fork_for_payment(game)),
                            obligations,
                            producer,
                        ) {
                            return Some(path);
                        }
                    }
                    fee_purpose = std::slice::from_ref(&activation.mana_cost.purpose);
                }
                _ => return None,
            }
        }
        let funding = !fee_purpose.is_empty();
        let awaiting_return = !self.payment.tapped_return_holds(game, |_| true);
        if !funding && obligations.is_empty() {
            return (!awaiting_return && self.graveyard_holds(game)).then(Vec::new);
        }
        // Once the last cost is covered, feasibility needs no further sources.
        // Witnesses still follow the ordered search to choose a payment.
        if self.mode == SearchMode::Feasibility
            && self.policy == SourcePolicy::All
            && !funding
            && self.prefix_taps.is_none()
            && !awaiting_return
            && matches!(obligations, [Obligation::Pay { cost, taps: Taps::None }] if pool.can_pay(cost))
            && self.payment.tapped_return.is_none()
            && self.payment.graveyard.is_none()
        {
            return Some(Vec::new());
        }
        let (model, profile) = self.reserved_model(game, obligations, help);
        if !funding
            && (!self.graveyard_reachable(game, &model)
                || awaiting_return
                    && !self.tapped_return_reachable(game, &model, profile, obligations))
        {
            return None;
        }
        if self.residual_shortfall(game, &model, pool, obligations) {
            return None;
        }
        if !funding && self.closed_waterbend_shortfall(&model, profile, pool, obligations) {
            return None;
        }
        let life_to_mana = self.policy == SourcePolicy::All
            && self.prefix_taps.is_none()
            && self.payment.mana_abilities_open(obligations)
            && game.life_to_mana_permission(player).is_some();
        // CR 605.3b. With an empty pool a chain of upfront fees needs
        // a first producer. No activation has resolved yet, so only the
        // price of starting matters, irrespective of eventual output.
        if funding && pool.total() == 0 && !life_to_mana && self.payment.hand.is_none() {
            let board = game.layer_board();
            if board.play_rules[player.0]
                .activation_cost_modifiers
                .is_empty()
                && model.sources.iter().all(|source| {
                    source.fixed.is_none()
                        && source.abilities.iter().all(|ability| {
                            let ManaActivationKind::Activated(index) = ability.kind else {
                                return false;
                            };
                            let definition =
                                &board.view(source.permanent).activated_abilities[index];
                            ability.cost.generic_requirement() > 0
                                && ability.chosen.is_none()
                                && definition.cost_modifications.is_empty()
                                && !definition.restrictions.power_up
                                && !definition.waterbend
                        })
                })
            {
                return None;
            }
        }
        let loses_rules = model
            .sources
            .iter()
            .flat_map(|s| &s.abilities)
            .any(|a| a.facts.sacrifices && a.facts.rule_source);
        // A source can produce mana before another ability sacrifices or
        // exiles it as a cost (CR 118.3, 602.2b). Keep that order on the fork.
        let mut cost_consumed: FastHashSet<_> = model
            .sources
            .iter()
            .flat_map(|source| &source.abilities)
            .filter_map(|ability| {
                ability
                    .chosen
                    .as_ref()
                    .filter(|cost| matches!(cost.how, How::Exiled | How::Sacrificed))
            })
            .flat_map(|cost| cost.candidates.iter().copied())
            .collect();
        if model.scan.is_some_and(|scan| scan.activation_facts.forage) {
            cost_consumed.extend(game.forage_food_candidates(player, Asker::Rules));
        }
        // A sacrifice can supply cards for evidence or forage even when
        // none of its mana can pay the outer cost.
        let needs_graveyard = model
            .scan
            .is_some_and(|scan| scan.activation_facts.chooses_graveyard());
        let roles: Vec<_> = model
            .sources
            .iter()
            .map(|source| {
                let consumed_by_cost = cost_consumed.contains(&source.permanent);
                let tracks_return = self.payment.tapped_return.is_some();
                let creature =
                    tracks_return && game.permanent_is_battlefield_creature(source.permanent);
                let abilities: Vec<_> = source
                    .abilities
                    .iter()
                    .map(|a| {
                        // A fee can consume mana bought with life, and a life
                        // gain can fund the caller's next purchase.
                        if consumed_by_cost
                            || life_to_mana && (a.cost.mana_value > 0 || a.life_delta > 0)
                            || tracks_return
                                && (a.facts.sacrifices
                                    || creature && a.tap_source
                                    || tapped_by_cost(a).is_some())
                        {
                            return PaymentCoupling::Mutator;
                        }
                        let role = coupling(
                            profile,
                            help,
                            loses_rules,
                            self.payment.graveyard.is_some() || needs_graveyard,
                            a,
                        );
                        if awaiting_return && role == PaymentCoupling::Invariant {
                            PaymentCoupling::Sensitive
                        } else {
                            role
                        }
                    })
                    .collect();
                let fixed = if profile.stateful_tap() || creature || consumed_by_cost {
                    PaymentCoupling::Mutator
                } else if profile.sensitive_tap()
                    || loses_rules
                    || abilities.contains(&PaymentCoupling::Mutator)
                {
                    PaymentCoupling::Sensitive
                } else {
                    PaymentCoupling::Invariant
                };
                (fixed, abilities)
            })
            .collect();
        if !funding && !profile.reads.facts.has(FactMask::MANA) && !awaiting_return {
            if let Some(path) = self.pure_finish(game, &model, &roles, pool.clone(), obligations) {
                return Some(path);
            }
        }

        // Invariant steps — and sensitive steps when nothing left can mutate the
        // board — only need native transitions while funding a native activation.
        // Else the pure finish already accounted for their supply.
        let mut classes = SourceClassCache::new(&model, obligations, fee_purpose);
        classes.share_land_transitions(game, self.payment);
        let prefix_taps = self.prefix_taps;
        let all_sources = self.policy.allows_activations() && prefix_taps.is_none();
        let life_mutates = profile.activation_mutates(
            ActivationFacts {
                life: true,
                ..Default::default()
            },
            Help::default(),
        );
        let can_mutate = model
            .sources
            .iter()
            .zip(&roles)
            .any(|(source, (fixed, abilities))| {
                source.fixed.is_some() && *fixed == PaymentCoupling::Mutator
                    || all_sources
                        && abilities
                            .iter()
                            .any(|&role| role == PaymentCoupling::Mutator)
            })
            || obligations.iter().any(|obligation| match obligation {
                Obligation::Helped(helped) => {
                    (profile.stateful_tap() || awaiting_return)
                        && (helped.permissions.help.convoke
                            || helped.permissions.help.improvise
                            || helped.permissions.help.tap_creatures
                            || helped.permissions.waterbend > 0)
                        || helped.life.amount > 0 && life_mutates
                }
                Obligation::PayLife(cost) => cost.amount > 0 && life_mutates,
                _ => false,
            });
        let production_allowed = funding
            || match obligations.first() {
                Some(Obligation::Pay { cost, .. }) => cost.mana_value > 0 || awaiting_return,
                Some(Obligation::Helped(helped)) => {
                    helped.cost.mana_value > 0
                        || awaiting_return && helped.permissions.stage.mana_abilities_open()
                }
                _ => false,
            };
        let inert_board = !needs_graveyard
            && !funding
            && profile.inert_for_unused_mana()
            && self.payment.graveyard.is_none()
            && self.payment.tapped_return.is_none()
            && help.delve.is_none();
        let useful_mana = |output: &Mana| {
            obligations.iter().any(|obligation| match obligation {
                Obligation::Pay { cost, .. } => output.usable_total(cost) > 0,
                Obligation::Helped(helped) => output.usable_total(&helped.cost) > 0,
                _ => false,
            }) || model.sources.iter().any(|source| {
                source
                    .abilities
                    .iter()
                    .any(|fee| fee.cost.mana_value > 0 && output.usable_total(&fee.cost) > 0)
            })
        };
        let useful_output = |ability: &ManaActivation| {
            if !inert_board
                || ability.facts.rule_source
                || ability.facts.unverified_suffix
                || ability.facts.read_source
                || ability.life_delta > 0
            {
                return true;
            }
            ability.outputs.iter().any(useful_mana)
        };
        for (index, (source, (fixed, roles))) in model
            .sources
            .iter()
            .zip(&roles)
            .enumerate()
            .filter(|_| production_allowed)
        {
            let steps = source
                .fixed
                .iter()
                .map(|_| (*fixed, ManaActivationKind::FixedTap))
                .chain(
                    source
                        .abilities
                        .iter()
                        .zip(roles)
                        .filter_map(|(ability, &role)| {
                            (all_sources && useful_output(ability)).then_some((role, ability.kind))
                        }),
                );
            let mut steps = steps
                .filter(|(role, _)| {
                    funding
                        || *role == PaymentCoupling::Mutator
                        || (*role == PaymentCoupling::Sensitive && can_mutate)
                })
                .peekable();
            if steps.peek().is_none() || !classes.first_transition(game, index) {
                continue;
            }
            for (_, kind) in steps {
                self.prefix_taps = prefix_taps.map(|budget| budget - 1);
                let path = match kind {
                    ManaActivationKind::Activated(ability) if self.payment.graveyard.is_some() => {
                        let producer = ManaProducer {
                            before: game,
                            permanent: source.permanent,
                            ability,
                        };
                        self.visit(producer.begin(player), obligations, Some(&producer))
                    }
                    _ => self.after(
                        fork_for_payment(game),
                        obligations,
                        PaymentCandidate::Produce(source.permanent, kind),
                    ),
                };
                self.prefix_taps = prefix_taps;
                if let Some(path) = path {
                    return Some(prepend(kind.step(source.permanent), path));
                }
            }
        }
        if life_to_mana && production_allowed && model.life.can_pay(1) {
            // Bound repeated production by the pips it could fund. The active
            // fee comes before the saved caller and can spend the same pool.
            let colorless = Mana {
                mana: [0, 0, 0, 0, 0, u8::MAX],
                classes: None,
            };
            let needed = obligations
                .iter()
                .filter_map(|obligation| match obligation {
                    Obligation::Pay { cost, .. } => Some(cost),
                    Obligation::Helped(helped) => Some(&helped.cost),
                    _ => None,
                })
                .map(|cost| colorless.spendable_units(cost))
                .sum::<u16>();
            let fee = match game.state.suspended_decision.as_ref().map(|s| &s.decision) {
                Some(Decision::ManaUpfront { activation, .. }) if funding => {
                    colorless.spendable_units(&activation.mana_cost)
                }
                _ => 0,
            };
            let pooled = u16::from(pool.mana[Color::Colorless as usize]);
            if pooled < needed + fee {
                // With stable rules each life buys one unrestricted {C}. Prove
                // only this suffix, never spend life or synthesize a witness.
                if self.mode == SearchMode::Feasibility
                    && !funding
                    && !life_mutates
                    && !profile.reads.facts.has(FactMask::MANA)
                    && self.payment.graveyard.is_none()
                    && self.payment.tapped_return.is_none()
                    && pool.classes.is_none()
                    && model.life.can_pay(u32::from(needed - pooled))
                    && matches!(obligations, [Obligation::Pay { cost, taps: Taps::None }]
                        if !cost.has_phyrexian() && colorless.can_pay(cost))
                {
                    debug_assert!(self
                        .after(
                            fork_for_payment(&game),
                            obligations,
                            PaymentCandidate::PayLifeToAddMana,
                        )
                        .is_some());
                    return Some(Vec::new());
                }
                if let Some(path) = self.after(
                    fork_for_payment(&game),
                    obligations,
                    PaymentCandidate::PayLifeToAddMana,
                ) {
                    return Some(prepend(PaymentStep::PayLifeToAddMana, path));
                }
            }
        }
        if let Some(hand) = self.payment.hand.as_ref().filter(|_| {
            production_allowed && all_sources && self.payment.mana_abilities_open(obligations)
        }) {
            let mut seen = Vec::new();
            for &(object, index) in &hand.sources {
                let Some(output) = game.hand_mana_output(player, object, index) else {
                    continue;
                };
                if inert_board && !useful_mana(&output) {
                    continue;
                }
                if seen
                    .iter()
                    .any(|&(other, i)| index == i && hand.equivalent(game, object, other))
                {
                    continue;
                }
                seen.push((object, index));
                if let Some(path) = self.after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::ActivateCard(object, index),
                ) {
                    return Some(prepend(PaymentStep::ActivateCard(object, index), path));
                }
            }
        }
        if funding {
            return None;
        }

        if self.policy.allows_life() {
            for payment in model
                .life
                .owed_substitutions(obligations, model.life_colors)
            {
                if let Some(path) = self.after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::PayLife(payment),
                ) {
                    return Some(prepend(PaymentStep::PayLife(payment), path));
                }
            }
        }

        let (first, tail) = obligations.split_first()?;
        match first {
            Obligation::Helped(helped) => self.pay_helped(game, &model, helped, obligations),
            Obligation::Pay {
                cost,
                taps: Taps::None,
            } => self
                .spend(input, cost, |search, board| {
                    search.visit_board(board, tail, None)
                })
                .map(|path| prepend(PaymentStep::Spend, path)),
            Obligation::Pay { .. } => unreachable!("native search receives unsplit help"),
            Obligation::Choose(_) => unreachable!("the native activation owns its cost choices"),
            Obligation::PayLife(amount) => {
                if !amount.permits(model.life_colors) {
                    return None;
                }
                let budget = game.life_budget(player);
                let paid = budget.pay(amount.amount)?;
                if paid.library_for_life != budget.library_for_life {
                    // CR 614.1a, 118.11: the payment exiles cards, which a
                    // field restore cannot undo, so pay on a fork.
                    let mut fork = fork_for_payment(game);
                    fork.exile_for_life(player, amount.amount).ok()?;
                    return self.visit_board(&mut Some(fork), tail, None);
                }
                // Life loss changes only these two memo fields. On failure
                // this fork only unwinds through Exile and zero-cost tails,
                // which need the pre-payment values for their own records.
                let life = game.state.players[player.0].life;
                let lost = game.state.turn.history[player.0].life_lost;
                let game = input.as_mut()?;
                game.change_life(player, -(amount.amount as i32)).ok()?;
                let result = self.visit_board(input, tail, None);
                if result.is_none() {
                    let state = &mut input.as_mut()?.state;
                    *state.life_mut(player)? = life;
                    state
                        .record_player(player, PlayerHistoryFact::LifeLost)
                        .life_lost = lost;
                }
                result
            }
            Obligation::Exile(_) => self.visit_board(input, tail, None),
            Obligation::Output { .. } => unreachable!("the native activation owns its output"),
        }
    }

    /// With independent taps, the remaining colors form one capacity
    /// in the payment graph. A witness still needs the actual sequence.
    fn split_payable(
        &self,
        game: &Game,
        obligations: &[Obligation],
        choices: &[Mana],
        production: &ManaProduction,
        help: Help,
    ) -> Option<bool> {
        let ManaProduction::Split {
            split,
            tapped,
            then,
            ..
        } = production
        else {
            return None;
        };
        let player = self.payment.player;
        if self.policy != SourcePolicy::All
            || obligations.is_empty()
            || !then.is_empty()
            || tapped.as_ref().is_some_and(|tap| {
                tap.multiplier != 1 || !game.production_bonuses(player, tap).is_empty()
            })
            || self.payment.has_auxiliary_costs_or_sources()
            || game.life_to_mana_permission(player).is_some()
            || game.state.suspended_decision.as_ref()?.decisions().count() != 1
        {
            return None;
        }
        let (model, profile) = self.reserved_model(game, obligations, help);
        if profile.stateful_tap()
            || profile.reads.facts.has(FactMask::MANA)
            || profile.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT)
            || any_activation_mutates(&model.sources, profile, help)
        {
            return None;
        }
        let demand = Demand::new(model.life, obligations, self.policy, model.life_colors)?;
        let mut pool = game.pooled_mana(player);
        pool.add(&split.chosen_mana());
        let mut index = SupplyIndex::projected(
            model
                .sources
                .iter()
                .map(|source| (source, true, source.abilities.iter())),
        );
        index.add_split(choices, split.remaining);
        index.payable(&pool, &demand, [None; 3], None)
    }

    fn mana_output(
        &mut self,
        input: &mut Option<Game>,
        obligations: &[Obligation],
        modes: Vec<usize>,
        producer: Option<&ManaProducer<'_>>,
    ) -> Option<Vec<PaymentStep>> {
        let player = self.payment.player;
        let mut modes = modes.into_iter();
        let mut output = |game, mode| {
            self.after(game, obligations, PaymentCandidate::Mode(mode))
                .map(|path| prepend(PaymentStep::Output(mode), path))
        };
        if producer.is_none() && modes.len() == 1 {
            return output(input.take()?, modes.next()?);
        }
        if let Some(producer) = producer {
            let first = modes.next()?;
            let path = output(input.take()?, first);
            if path.is_some() {
                return path;
            }
            // Keep the failed choice board available to the caller's memo,
            // even when feasibility collapsed the outputs to a single mode.
            *input = Some(producer.output_choice(player)?);
        }
        let game = input.as_ref()?;
        modes.find_map(|mode| output(fork_for_payment(game), mode))
    }

    /// Try paying from the current board without another mutating step.
    fn pure_finish(
        &self,
        game: &Game,
        model: &PaymentModel,
        roles: &[(PaymentCoupling, Vec<PaymentCoupling>)],
        pool: Mana,
        obligations: &[Obligation],
    ) -> Option<Vec<PaymentStep>> {
        // The sources left to the pure model put no card into a graveyard.
        if !self.graveyard_holds(game) {
            return None;
        }
        let mut concrete = Vec::new();
        for obligation in obligations {
            if let Obligation::Helped(helped) = obligation {
                concrete.extend(game.help_obligations_excluding(
                    self.payment.player,
                    &helped.cost,
                    helped.permissions,
                    helped.life,
                    &self.reserved_graveyard,
                ));
            } else {
                concrete.push(obligation.clone());
            }
        }
        let projected_plan = |pool: &Mana, concrete: &[Obligation]| {
            let mut pure = model.clone();
            for (source, (fixed, roles)) in Arc::make_mut(&mut pure.sources).iter_mut().zip(roles) {
                if *fixed == PaymentCoupling::Mutator {
                    source.reserve_tap();
                }
                let mut roles = roles.iter();
                source
                    .abilities
                    .retain(|_| *roles.next().unwrap() != PaymentCoupling::Mutator);
            }
            pure.problem(pool, concrete)
                .with_policy(self.policy)
                .projected_plan()
        };
        if self.mode != SearchMode::Witness && self.policy == SourcePolicy::All {
            if let Some(demand) = Demand::new(model.life, &concrete, self.policy, model.life_colors)
            {
                let payable = demand.without_taps(&pool).or_else(|| {
                    let projected =
                        model
                            .sources
                            .iter()
                            .zip(roles)
                            .map(|(source, (fixed, roles))| {
                                let abilities = source.abilities.iter().zip(roles).filter_map(
                                    |(ability, role)| {
                                        (*role != PaymentCoupling::Mutator).then_some(ability)
                                    },
                                );
                                (source, *fixed != PaymentCoupling::Mutator, abilities)
                            });
                    SupplyIndex::projected_payable(projected, &pool, &demand)
                });
                if let Some(payable) = payable {
                    #[cfg(debug_assertions)]
                    if model.sources.len() <= 8 {
                        assert_eq!(
                            payable,
                            projected_plan(&pool, &concrete).is_some(),
                            "indexed finish differs from projected payment"
                        );
                    }
                    return payable.then(Vec::new);
                }
            }
        }
        // The direct solver reads only fixed outputs and taps. If projection
        // preserves those taps and removes every activation, it can read the
        // reserved sources in place, in the same order.
        let direct = model.direct_shape(&concrete, self.policy).filter(|_| {
            self.policy == SourcePolicy::All
                && roles.iter().all(|(fixed, abilities)| {
                    *fixed != PaymentCoupling::Mutator
                        && abilities
                            .iter()
                            .all(|role| *role == PaymentCoupling::Mutator)
                })
        });
        if let Some(payment) = direct {
            // This branch projected away the activations. Asking for a
            // fixed-only match reads the same remaining taps in place.
            if payment.split.is_none() {
                if let Some(path) = model.indexed_plan(&pool, &concrete, SourcePolicy::FixedOnly) {
                    return path;
                }
            }
            return model.direct_witness(pool, &payment);
        }
        projected_plan(&pool, &concrete)
    }

    fn pay_helped(
        &mut self,
        game: &Game,
        model: &PaymentModel<'_>,
        helped: &HelpedCost,
        obligations: &[Obligation],
    ) -> Option<Vec<PaymentStep>> {
        let player = self.payment.player;
        let cost = game.cost_after_delve_excluding(
            player,
            &helped.cost,
            helped.permissions.help,
            &self.reserved_graveyard,
        );
        if game.state.players[player.0].mana_pool.mana().can_pay(&cost) {
            let mut after_spend: Vec<_> = Obligation::life(helped.life).into_iter().collect();
            after_spend.extend_from_slice(&obligations[1..]);
            if let Some(path) =
                self.spend(&mut Some(fork_for_payment(game)), &cost, |search, board| {
                    search.visit_board(board, &after_spend, None)
                })
            {
                return Some(prepend(PaymentStep::Spend, path));
            }
        }
        let mut classes = SourceClassCache::new(model, obligations, &[]);
        for (index, source) in model
            .sources
            .iter()
            .enumerate()
            .filter(|(_, source)| source.untapped && source.waterbend)
        {
            let payments = game.tap_payments(&helped.cost, helped.permissions, source.permanent);
            if payments.is_empty() || !classes.first_transition(game, index) {
                continue;
            }
            for payment in payments {
                let step = if payment.toward == Toward::Waterbend {
                    PaymentStep::Waterbend(source.permanent)
                } else {
                    PaymentStep::Convoke(source.permanent)
                };
                if let Some(path) = self.after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::HelpTap(source.permanent, payment),
                ) {
                    return Some(prepend(step, path));
                }
            }
        }
        None
    }

    fn choose_object(
        &mut self,
        game: &Game,
        obligations: &[Obligation],
        model: &PaymentModel<'_>,
        choice: &ChosenObjects,
    ) -> Option<Vec<PaymentStep>> {
        let mut classes = SourceClassCache::new(model, obligations, &[]);
        classes.share_land_transitions(game, self.payment);
        model
            .chosen_candidates(&model.resources(), choice)
            .filter(|&index| classes.first_transition(game, index))
            .find_map(|index| {
                let source = &model.sources[index];
                self.after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::Chosen(source.permanent),
                )
                .map(|path| prepend(PaymentStep::Choose(source.object), path))
            })
    }

    fn forage(
        &mut self,
        game: &Game,
        obligations: &[Obligation],
        exiled: u8,
    ) -> Option<Vec<PaymentStep>> {
        if self.prefix_taps.is_some() {
            return None;
        }
        let player = self.payment.player;
        let choose = |search: &mut Self, object| {
            search
                .after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::ForageObject(object),
                )
                .map(|path| prepend(PaymentStep::Choose(object), path))
        };
        if exiled == 0 {
            let foods = game.available_forage_foods(player, &self.payment.reservations, None);
            if let Some(path) = foods
                .filter(|(_, rep)| rep.is_none())
                .find_map(|(object, _)| choose(self, object))
            {
                return Some(path);
            }
        }
        let mut cards = game.available_forage_cards(player, exiled, &self.reserved_graveyard);
        if self.payment.evidence_by_value(game) {
            let needs_evidence =
                game.shared_payment_sources(player)
                    .activation_facts
                    .collect_evidence
                    || self.payment.graveyard.as_ref().is_some_and(|cost| {
                        matches!(cost.need, GraveyardExileNeed::Evidence { .. })
                    });
            if needs_evidence {
                cards.sort_by_key(|&id| game.object_mana_value(id));
                cards.dedup_by_key(|id| game.object_mana_value(*id));
            } else {
                cards.truncate(1);
            }
        }
        cards.into_iter().find_map(|object| choose(self, object))
    }

    fn collect_evidence(
        &mut self,
        game: &Game,
        obligations: &[Obligation],
        activation: &ManaUpfrontActivation,
        min: u16,
    ) -> Option<Vec<PaymentStep>> {
        if self.prefix_taps.is_some() {
            return None;
        }
        let player = self.payment.player;
        let value = game.mana_evidence_value(activation);
        let remaining = min.saturating_sub(value);
        let reads = game
            .layer_board()
            .arithmetic
            .reads
            .facts
            .has(FactMask::GRAVEYARD);
        if remaining == 0 {
            let path = self.after(
                fork_for_payment(game),
                obligations,
                PaymentCandidate::PayEvidence,
            );
            if path.is_some() || !reads {
                return path;
            }
        }
        let cards = || {
            game.available_evidence(player, activation)
                .filter(|id| !self.reserved_graveyard.contains(id))
        };
        if !game.has_evidence(cards(), min, value) {
            return None;
        }
        let by_value = self.payment.evidence_by_value(game);
        let mut choices = Vec::new();
        let mut seen = FastHashSet::default();
        let mut finish = None;
        for object in cards() {
            let mv = u16::from(game.object_mana_value(object));
            if mv == 0 && !reads {
                continue;
            }
            // A smaller finishing card leaves at least as much for every
            // later threshold. Smaller partial payments can pack differently.
            if by_value && mv >= remaining {
                if finish.is_none_or(|(best, _)| mv < best) {
                    finish = Some((mv, object));
                }
            } else if !by_value || seen.insert(mv) {
                choices.push(object);
            }
        }
        finish
            .into_iter()
            .map(|(_, id)| id)
            .chain(choices)
            .find_map(|id| {
                self.after(
                    fork_for_payment(game),
                    obligations,
                    PaymentCandidate::EvidenceCard(id),
                )
            })
    }

    fn fund_upfront(
        &mut self,
        input: &mut Option<Game>,
        obligations: &[Obligation],
        producer: Option<&ManaProducer<'_>>,
    ) -> Option<Vec<PaymentStep>> {
        let game = input.as_mut()?;
        let caller = game.state.suspended_decision_mut().take()?;
        let Decision::ManaUpfront { activation, .. } = &caller.decision else {
            *game.state.suspended_decision_mut() = Some(caller);
            return None;
        };
        let prefix_taps = self.prefix_taps.take();
        let path = if activation.mana_cost.mana_value == 0 {
            if upfront_payable(game, &caller).is_some() {
                game.complete_mana_upfront(caller)
                    .ok()
                    .and_then(|_| self.visit(input.take()?, obligations, producer))
            } else {
                *game.state.suspended_decision_mut() = Some(caller);
                None
            }
        } else {
            // Positive fees spend on forks. Restore the unspent caller for
            // memoization and keep the funded fork for alternate outputs.
            let path = self.spend(input, &activation.mana_cost, |search, board| {
                complete_upfront(board.as_mut()?, caller.clone())?;
                search.visit_board(board, obligations, None)
            });
            *input.as_mut()?.state.suspended_decision_mut() = Some(caller);
            path
        };
        self.prefix_taps = prefix_taps;
        path.map(|path| prepend(PaymentStep::Spend, path))
    }

    fn spend<F>(
        &mut self,
        input: &mut Option<Game>,
        cost: &ManaCost,
        mut finish: F,
    ) -> Option<Vec<PaymentStep>>
    where
        F: FnMut(&mut Self, &mut Option<Game>) -> Option<Vec<PaymentStep>>,
    {
        self.spend_inner(input, cost, &mut finish, &mut FastHashSet::default())
    }

    fn spend_inner<F>(
        &mut self,
        input: &mut Option<Game>,
        cost: &ManaCost,
        finish: &mut F,
        visited: &mut FastHashSet<(Mana, ManaCost)>,
    ) -> Option<Vec<PaymentStep>>
    where
        F: FnMut(&mut Self, &mut Option<Game>) -> Option<Vec<PaymentStep>>,
    {
        if cost.mana_value == 0 {
            return finish(self, input);
        }
        let game = input.as_ref()?;
        let player = self.payment.player;
        let pool = game.state.players[player.0].mana_pool.mana();
        if !pool.can_pay(cost) || !visited.insert((pool.clone(), cost.clone())) {
            return None;
        }
        pool.spending_choices(cost).into_iter().find_map(|choice| {
            let mut fork = fork_for_payment(game);
            fork.spend_mana_unit(player, &choice, cost);
            self.spend_inner(&mut Some(fork), &choice.remaining, finish, visited)
        })
    }
}

/// Colors that can change feasibility through a cost or a production trigger.
/// Only the search may discard dominated modes. A menu can share the answer
/// for equivalent modes, but the chosen color still reaches the real pool.
struct OutputDemand {
    raw_colors: u8,
    credited_colors: u8,
    purposes: Vec<SpendingContext>,
}

impl OutputDemand {
    fn read(
        game: &Game,
        player: PlayerId,
        pool: &Mana,
        obligations: &[Obligation],
        production: &ManaProduction,
    ) -> Option<Self> {
        let ManaProduction::Output { then, tapped, .. } = production else {
            return None;
        };
        if !then.is_empty() {
            return None;
        }
        game.with_layer_board(|board| {
            let profile = board.arithmetic;
            if profile.reads.facts.has(FactMask::MANA)
                || profile.flags.has(PaymentMask::DYNAMIC_WRITES_NON_PT)
            {
                return None;
            }
            let mut demand = Self {
                raw_colors: 0,
                credited_colors: 0,
                purposes: Vec::new(),
            };
            let mut owed = [0u32; 5];
            let mut can_credit_pool = true;
            for obligation in obligations {
                let cost = match obligation {
                    Obligation::Pay { cost, .. } => cost,
                    Obligation::Helped(helped) => &helped.cost,
                    _ => return None,
                };
                demand.record(cost);
                can_credit_pool &= cost.hybrid.is_empty()
                    && cost.monocolored_hybrid().is_empty()
                    && cost.phyrexian == [0; 5];
                for (total, count) in owed.iter_mut().zip(cost.cost) {
                    *total += u32::from(count);
                }
            }
            for permanent in game.iter_battlefield_permanents(player) {
                let object = game.live_permanent(permanent).object;
                for ability in board
                    .view(permanent)
                    .activated_abilities
                    .iter()
                    .map(|effective| &**effective)
                    .chain(&game.state[object].activated_abilities)
                {
                    if (ability.mana_cost.mana_value > 0
                        || ability.mana_cost.x > 0
                        || !ability.cost_modifications.is_empty())
                        && ability.is_mana_ability()
                    {
                        can_credit_pool = false;
                        demand.record(&ability.mana_cost);
                    }
                }
            }
            // An activation fee could consume a color before the final spend.
            // Restricted output may pay a colored pip and free pooled mana
            // for a generic pip or a different purpose (CR 106.6).
            demand.credited_colors = demand.raw_colors;
            if can_credit_pool {
                for (i, available) in pool.unrestricted_colors().into_iter().take(5).enumerate() {
                    if u32::from(available) >= owed[i] {
                        demand.credited_colors &= !(1 << i);
                    }
                }
            }
            if let Some(tap) = tapped.as_ref().filter(|tap| !tap.matched.is_empty()) {
                for trigger in game.matching_mana_triggers(board, player, tap) {
                    if let TriggeredManaOutput::FixedIfProduced { produced, .. } =
                        trigger.output.as_ref()
                    {
                        demand.raw_colors |= produced.bit();
                        demand.credited_colors |= produced.bit();
                    }
                }
            }
            Some(demand)
        })
    }

    fn record(&mut self, cost: &ManaCost) {
        self.raw_colors |= cost.color_bits();
        if !self.purposes.contains(&cost.purpose) {
            self.purposes.push(cost.purpose.clone());
        }
    }

    // Single-type production also keeps OneProducedType bonuses equivalent.
    fn ordinary(&self, choice: &Mana) -> Option<(bool, u8)> {
        if !choice.classes().is_empty() || choice.mana[5] != 0 {
            return None;
        }
        let mut colors = choice.mana.iter().enumerate().filter(|(_, n)| **n != 0);
        let (i, &amount) = colors.next()?;
        colors
            .next()
            .is_none()
            .then_some((self.credited_colors & (1 << i) != 0, amount))
    }

    fn dominant_amount(&self, choices: &[Mana]) -> u8 {
        choices
            .iter()
            .filter_map(|choice| match self.ordinary(choice) {
                Some((true, amount)) => Some(amount),
                _ => None,
            })
            .max()
            .unwrap_or_default()
    }
}

impl CoupledPayment<'_> {
    fn choice_demand(&self, model: &PaymentModel) -> Option<OutputDemand> {
        let Decision::ManaChoice { production, .. } =
            &self.game.state.suspended_decision.as_ref()?.decision
        else {
            return None;
        };
        OutputDemand::read(
            self.game,
            self.player,
            self.game.state.players[self.player.0].mana_pool.mana(),
            &self.game.payment_obligations_for(self.player, model),
            production,
        )
    }

    #[cold]
    #[inline(never)]
    pub(super) fn choice_modes(&self, model: &PaymentModel, choices: &[Mana]) -> Vec<usize> {
        let demand = self.choice_demand(model);
        let mut cached = None;
        (0..choices.len())
            .filter(|&mode| {
                let payable = || {
                    self.game
                        .mana_choice_payable(self.player, model, choices, mode)
                };
                let Some((false, amount)) =
                    demand.as_ref().and_then(|d| d.ordinary(&choices[mode]))
                else {
                    return payable();
                };
                if let Some((_, answer)) = cached.filter(|(n, _)| *n == amount) {
                    debug_assert_eq!(answer, payable());
                    return answer;
                }
                let answer = payable();
                cached = Some((amount, answer));
                answer
            })
            .collect()
    }
}

/// Order output modes for feasibility (missing required colors first) and
/// collapse choices that differ only in undemanded colors or unspendable
/// restricted classes when no payment rule reads the mana pool.
pub(super) fn feasibility_mana_outputs(
    game: &Game,
    player: PlayerId,
    choices: &[Mana],
    pool: &Mana,
    obligations: &[Obligation],
    production: &ManaProduction,
) -> Vec<usize> {
    let preferred = preferred_mana_output(choices, pool, obligations);
    let ordered = preferred
        .into_iter()
        .chain((0..choices.len()).filter(|&mode| Some(mode) != preferred));
    if choices.len() <= 1 {
        return ordered.collect();
    }
    let Some(demand) = OutputDemand::read(game, player, pool, obligations, production) else {
        return ordered.collect();
    };
    let dominant = demand.dominant_amount(choices);
    let canonical = |amounts: &[u8; 6], colors: u8| -> ([u8; 5], u16, u8) {
        let mut kept = [0u8; 5];
        let mut other = 0u16;
        for i in 0..5 {
            if colors & (1 << i) != 0 {
                kept[i] = amounts[i];
            } else {
                other += u16::from(amounts[i]);
            }
        }
        (kept, other, amounts[5])
    };
    let mut seen = FastHashSet::default();
    ordered
        .filter(|&mode| {
            let choice = &choices[mode];
            if matches!(demand.ordinary(choice), Some((false, n)) if n <= dominant) {
                return false;
            }
            let classes: Vec<_> = choice
                .classes()
                .iter()
                .filter(|(class, amounts)| {
                    *amounts != [0; 6] && demand.purposes.iter().any(|p| class.allows(p))
                })
                .map(|(class, amounts)| (class.clone(), canonical(amounts, demand.raw_colors)))
                .collect();
            seen.insert((canonical(&choice.mana, demand.credited_colors), classes))
        })
        .collect()
}

/// Prefer an output that covers a required mana type the pool lacks.
fn preferred_mana_output(
    choices: &[Mana],
    pool: &Mana,
    obligations: &[Obligation],
) -> Option<usize> {
    let cost = match obligations.first()? {
        Obligation::Pay { cost, .. } => cost,
        Obligation::Helped(helped) => &helped.cost,
        _ => return None,
    };
    let available = pool.usable_colors(&cost.purpose);
    choices.iter().position(|output| {
        let colors = output.usable_colors(&cost.purpose);
        (0..colors.len()).any(|i| colors[i] > 0 && available[i] < cost.cost[i])
    })
}

fn upfront_payable(game: &Game, caller: &SuspendedResolution) -> Option<()> {
    let Decision::ManaUpfront {
        player,
        permanent,
        activation,
        tap_remaining: 0,
        departure_remaining: 0,
        ..
    } = &caller.decision
    else {
        return None;
    };
    if game.state.permanents[*permanent].is_none()
        || !activation.life.permits(game.life_payment_colors(*player))
        || !game.life_budget(*player).can_pay(activation.life.amount)
        || game
            .upfront_tap_payers(*player, *permanent, activation)
            .is_none()
    {
        return None;
    }
    Some(())
}

fn complete_upfront(game: &mut Game, caller: SuspendedResolution) -> Option<()> {
    upfront_payable(game, &caller)?;
    game.finish_mana_fee(caller).ok()
}

fn fork_for_payment(game: &Game) -> Game {
    #[cfg(feature = "benchmark")]
    crate::benchmark_payments::coupled_fork();
    game.fork_unobserved()
}

fn prepend(step: PaymentStep, mut path: Vec<PaymentStep>) -> Vec<PaymentStep> {
    path.insert(0, step);
    path
}

#[cfg(test)]
mod memo_tests {
    use super::*;
    use crate::state::ability::AbilityKey;

    /// The once-each-turn ledger lives off the permanents, so the memo key
    /// must carry it for failed searches to stay exact.
    #[test]
    fn memo_key_separates_states_differing_only_in_a_spent_ability() {
        let unused = Game::new(
            ["a", "b"]
                .map(|name| {
                    crate::state::player::PlayerConfig::new(
                        name,
                        [("Forest".to_string(), 40)].into(),
                    )
                })
                .to_vec(),
            7,
            false,
        );
        let mut spent = unused.clone();
        let source = spent
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0))
            .iter()
            .copied()
            .next()
            .unwrap();
        let face = spent.state[source].definition_id;
        spent.spend_once_each_turn(AbilityKey::activated(source, face, 0));
        let mut table = CoupledMemoTable::default();
        let hash = table.miss(&unused, PlayerId(0), &[], None).unwrap();
        table.record(hash, &unused, PlayerId(0), &[], None);
        assert!(table.miss(&spent, PlayerId(0), &[], None).is_some());
        assert!(table
            .miss(&unused.clone(), PlayerId(0), &[], None)
            .is_none());
    }
}

#[cfg(test)]
mod reservations;
