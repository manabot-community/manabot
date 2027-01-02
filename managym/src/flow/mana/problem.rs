//! One demand against the shared supply at a payment boundary.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SearchMode {
    Witness,
    Feasibility,
}

impl<'a> PaymentModel<'a> {
    pub(super) fn current(
        game: &'a Game,
        player: PlayerId,
        sacrifice: Option<PermanentId>,
    ) -> Self {
        if let Some((_, payment, _)) = game.paying() {
            let help = payment.help_source().for_remaining_cost(payment.mana().0);
            PaymentModel::for_payment(game, player, sacrifice, payment, help)
        } else {
            PaymentModel::for_cost(
                game,
                player,
                sacrifice,
                HelpSource::Fixed(Help::default()),
                game.current_hand_mana(player),
                None,
                None,
                false,
            )
        }
    }

    pub(super) fn for_payment(
        game: &'a Game,
        player: PlayerId,
        sacrifice: Option<PermanentId>,
        payment: &Payment,
        help: HelpSource<'a>,
    ) -> Self {
        let graveyard = if payment.paying_mana() {
            let arrivals = game.graveyard_arrivals(player, payment);
            game.graveyard_cost(&payment.operation, Some(&payment.owed), &arrivals)
        } else {
            None
        };
        PaymentModel::for_cost(
            game,
            player,
            sacrifice,
            help,
            game.current_hand_mana(player),
            graveyard,
            game.announced_tapped_return(payment),
            !payment.paying_mana(),
        )
    }

    pub(in crate::flow) fn for_teamwork(
        game: &'a Game,
        player: PlayerId,
        help: HelpSource<'a>,
    ) -> Self {
        Self::for_cost(
            game,
            player,
            None,
            help,
            game.current_hand_mana(player),
            None,
            None,
            false,
        )
    }

    pub(super) fn for_cost(
        game: &'a Game,
        player: PlayerId,
        sacrifice: Option<PermanentId>,
        help: HelpSource<'a>,
        hand: Option<HandMana>,
        graveyard: Option<GraveyardExile>,
        tapped_return: Option<TappedReturn>,
        choosing_sacrifice: bool,
    ) -> Self {
        let scan = game.shared_payment_sources(player);
        let mut model = Self::from_scan(game, player, scan);
        // A funded graveyard bill still competes with evidence and forage.
        let graveyard = graveyard.filter(|cost| {
            scan.activation_facts.chooses_graveyard() || !game.graveyard_holds(player, cost)
        });
        let profile = game.with_layer_board(|board| board.arithmetic);
        // Reservations and closure use the same retained caller chain.
        let continuation = game
            .state
            .suspended_decision
            .as_ref()
            .map(SuspendedResolution::continuation);
        let decisions = continuation.iter().flatten().filter_map(|part| match part {
            ResolutionRef::Decision(decision) => Some(*decision),
            ResolutionRef::Frame(_) => None,
        });
        model.coupled = CoupledPayment::new(
            game,
            player,
            profile,
            help,
            scan,
            hand,
            graveyard,
            tapped_return,
            game.closed_mana_callers(player, decisions.clone())
                .next()
                .is_some(),
        );
        // Coupled search and delve account for individual cards. The count
        // matcher must not spend those cards a second time.
        let help = help.live(game, player);
        if model.coupled.is_some() || help.delve.is_some() {
            model.life.graveyard = 0;
        }
        if let Some(source) = sacrifice {
            model.reserve(SourceReservation::owed(source, false, true));
        }
        // An announcement survives nested mana decisions in pending_choice;
        // its resources are owed in every phase, not only mana spending.
        if let Some(PendingChoice::Pay { payment, .. }) = &game.pending_choice {
            game.reserve_announced_payment(payment, &mut model);
        }
        game.reserve_mana_callers(&mut model, decisions.clone().rev());
        for payment in game.closed_mana_callers(player, decisions) {
            game.close_mana_abilities(&mut model, player, payment);
        }
        game.mark_help_taps(&mut model, help);
        if !choosing_sacrifice
            && model
                .coupled
                .as_ref()
                .is_some_and(|coupled| coupled.has_independent_return(&model.sources, profile))
        {
            model.coupled = None;
        }
        model
    }

    pub(super) fn unreserved(game: &'a Game, player: PlayerId) -> Self {
        Self::from_scan(game, player, game.shared_payment_sources(player))
    }

    fn from_scan(game: &'a Game, player: PlayerId, scan: &'a ScannedSources) -> Self {
        Self {
            scan: Some(scan),
            cache: Some(&game.payment_cache),
            sources: scan.sources.clone(),
            life: game.life_budget(player),
            life_colors: game.life_payment_colors(player),
            coupled: None,
        }
    }

    /// The pending payment is reserved by every model. Hold a prospective
    /// activation's own costs separately so matching can reuse the scan
    /// index without taking a private copy of the source list.
    pub(super) fn for_announced(
        game: &'a Game,
        player: PlayerId,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
        help: HelpSource<'a>,
    ) -> Option<(Self, [Option<SourceReservation>; 2], LifeCost)> {
        if let Some((_, payment, _)) = game.paying() {
            let model = PaymentModel::for_payment(game, player, None, payment, help);
            return Some((model, [None; 2], payment.life_cost()));
        }
        let Operation::Activation {
            source, ability, ..
        } = operation
        else {
            return None;
        };
        let ability = ability.borrow();
        let source_reservation = if let ActivationSource::Permanent(permanent) = source {
            Some(SourceReservation::owed(
                *permanent,
                ability.taps_source(),
                ability.source_leaves(),
            ))
            .filter(|cost| cost.holds_in_place())
        } else {
            None
        };
        let grantor = if ability.has_grantor_cost() {
            Some(SourceReservation::owed(
                game.state
                    .permanent_of(ability.acquired?.attachment?.grantor)?,
                ability.grantor_costs().any(|how| how == How::Tapped),
                ability.grantor_costs().any(|how| how.leaves_battlefield()),
            ))
        } else {
            None
        };
        let graveyard = game.graveyard_cost(operation, None, &[]);
        let tapped_return = game.operation_tapped_return(operation);
        let mut model = PaymentModel::for_cost(
            game,
            player,
            None,
            help,
            game.activation_hand_mana(player, operation),
            graveyard,
            tapped_return,
            false,
        );
        if let ActivationSource::Permanent(permanent) = source {
            for (kind, amount) in ability.remove_source_counters().filter(|(kind, _)| {
                *kind != CounterKind::Loyalty || ability.loyalty_cost().is_none()
            }) {
                model.reserve(SourceReservation::Counters {
                    permanent: *permanent,
                    kind,
                    amount: i32::from(amount),
                });
            }
        }
        Some((
            model,
            [source_reservation, grantor],
            ability.life_cost().into(),
        ))
    }
}

/// Legality at one payment boundary. The model owns life and any
/// reservations already made. The problem adds the choices being considered.
#[derive(Clone)]
pub(super) struct PaymentProblem<'a> {
    model: &'a PaymentModel<'a>,
    pool: &'a Mana,
    obligations: &'a [Obligation],
    policy: SourcePolicy,
    reservations: [Option<SourceReservation>; 2],
    counted: Option<CountedTaps<'a>>,
}

#[derive(Clone, Copy)]
struct PinnedActivation<'a> {
    index: usize,
    source: &'a ManaSource,
    ability: &'a ManaActivation,
}

enum ReservationUse<'a> {
    Apply,
    Ignore,
    CheckWitness(&'a ManaSource),
}

impl PaymentModel<'_> {
    pub(super) fn problem<'a>(
        &'a self,
        pool: &'a Mana,
        obligations: &'a [Obligation],
    ) -> PaymentProblem<'a> {
        PaymentProblem {
            model: self,
            pool,
            obligations,
            policy: SourcePolicy::All,
            reservations: [None; 2],
            counted: None,
        }
    }
}

impl<'a> PaymentProblem<'a> {
    /// A single unreserved spend before any payment has begun.
    pub(super) fn fixed_mana_payable(
        game: &Game,
        player: PlayerId,
        pool: &Mana,
        cost: &ManaCost,
    ) -> Option<bool> {
        if game.pending_choice.is_some() || game.state.suspended_decision.is_some() {
            return None;
        }
        let scan = game.shared_payment_sources(player);
        let board = game.layer_board();
        if board.arithmetic.stateful_tap()
            || CoupledPayment::activations_coupled(
                game,
                player,
                board.arithmetic,
                Help::default(),
                scan,
            )
            || LifePayment::available(cost, game.life_payment_colors_on(&board, player))
        {
            return None;
        }
        let answer = scan.fixed_payable(pool, cost, SourcePolicy::All)?;
        debug_assert_eq!(
            answer,
            PaymentModel::unreserved(game, player)
                .problem(pool, &Obligation::mana_and_life(cost, LifeCost::default()))
                .is_feasible()
        );
        Some(answer)
    }

    /// A plain color can be credited to the pool. A split or stateful
    /// output must run its native decision before checking the remainder.
    pub(super) fn for_mana_choice(
        game: &Game,
        player: PlayerId,
        model: &PaymentModel,
        choices: &[Mana],
        mode: usize,
        search: SearchMode,
    ) -> Option<Vec<PaymentStep>> {
        let choice = choices.get(mode)?;
        if model.coupled.is_some() {
            return model
                .problem(
                    &game.pooled_mana(player),
                    &game.payment_obligations_for(player, model),
                )
                .solve(search, Some(PaymentCandidate::Mode(mode)), &OnceLock::new());
        }
        let (pool, obligations) = game.after_mana_choice(player, choice)?;
        let problem = model.problem(&pool, &obligations);
        match search {
            SearchMode::Feasibility => problem.is_feasible().then(Vec::new),
            SearchMode::Witness => problem.witness(),
        }
    }

    /// The payer has started spending. No new taps may fund this spend,
    /// even if a saved caller can still activate mana abilities later.
    pub(super) fn can_finish_spend(&self) -> bool {
        let model = self.model;
        let obligations = self.obligations.to_vec();
        let mut search = PaymentSearch::new(&obligations);
        model
            .search_path(
                PaymentSearchState {
                    resources: model.resources(),
                    pool: self.pool.clone(),
                    life: model.life,
                    obligations,
                    prefix: Some(0),
                    mana_abilities_closed: false,
                },
                self.policy,
                &mut search,
            )
            .is_some()
    }

    pub(super) fn projected_plan(&self) -> Option<Vec<PaymentStep>> {
        let Self {
            model,
            pool,
            obligations,
            policy,
            ..
        } = *self;
        if policy != SourcePolicy::FixedOnly {
            if let Some(path) = model.indexed_plan(pool, obligations, policy) {
                return path;
            }
        }
        // The fixed payer's search for useful follow-ups is bounded.
        // Retain its first-witness seed, including bundled production.
        if let Some(direct) = model
            .direct(obligations, policy)
            .filter(|direct| model.direct_split_is_fungible(pool, direct))
        {
            return model.direct_witness(pool.clone(), &direct);
        }
        model.cached_search(pool.clone(), obligations.to_vec(), policy)
    }

    pub(super) fn activation_is_legal(&self, index: usize, ability: usize) -> bool {
        let source = &self.model.sources[index];
        let ability = &source.abilities[ability];
        if self.model.coupled.is_some() {
            return self.step_is_legal(PaymentCandidate::Produce(source.permanent, ability.kind));
        }
        // At priority a fee-free activation doesn't need to fund a caller.
        if self.obligations.is_empty()
            && !ability.facts.chooses_graveyard()
            && ability.cost.mana_value == 0
            && ability
                .chosen
                .as_ref()
                .is_none_or(|cost| cost.remaining == 0)
        {
            return !ability.outputs.is_empty()
                && self.model.life.can_pay(ability.life_cost)
                && self.model.life.graveyard >= ability.graveyard_exile;
        }
        let mut owed = ability.obligations();
        owed.extend_from_slice(self.obligations);
        let pin = PinnedActivation {
            index,
            source,
            ability,
        };
        let matched = self.match_demand(&owed, Some(pin), &OnceLock::new());
        self.resolve_payability(&owed, Some(pin), matched)
    }

    pub(super) fn reserving(
        mut self,
        reservations: [Option<SourceReservation>; 2],
        counted: Option<CountedTaps<'a>>,
    ) -> Self {
        self.reservations = reservations;
        self.counted = counted;
        self
    }

    pub(super) fn with_policy(mut self, policy: SourcePolicy) -> Self {
        self.policy = policy;
        self
    }

    pub(super) fn reserving_tap(mut self, permanent: PermanentId) -> Self {
        self.reservations[0] = Some(SourceReservation::tap(permanent));
        self
    }

    pub(super) fn fixed_tap_is_legal(&self, permanent: PermanentId, output: &Mana) -> bool {
        if self.model.coupled.is_some() {
            return self.step_is_legal(PaymentCandidate::Produce(
                permanent,
                ManaActivationKind::FixedTap,
            ));
        }
        let mut pool = self.pool.clone();
        pool.add(output);
        self.model
            .problem(&pool, self.obligations)
            .reserving_tap(permanent)
            .is_feasible()
    }

    pub(super) fn is_feasible(&self) -> bool {
        self.feasible_with_supply(&OnceLock::new())
    }

    pub(super) fn feasible_with_supply(&self, local: &OnceLock<SupplyIndex>) -> bool {
        self.solve(SearchMode::Feasibility, None, local).is_some()
    }

    pub(super) fn step_is_legal(&self, step: PaymentCandidate) -> bool {
        self.solve(SearchMode::Feasibility, Some(step), &OnceLock::new())
            .is_some()
    }

    pub(super) fn witness(&self) -> Option<Vec<PaymentStep>> {
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::begin_plan(self.model.sources.len());
        let path = self.solve(SearchMode::Witness, None, &OnceLock::new());
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::end_plan(&path);
        path
    }

    pub(super) fn witness_after(&self, step: PaymentCandidate) -> Option<Vec<PaymentStep>> {
        self.solve(SearchMode::Witness, Some(step), &OnceLock::new())
    }

    /// In feasibility mode only presence matters. Direct arithmetic and the
    /// matcher can prove it without constructing any steps.
    fn solve(
        &self,
        mode: SearchMode,
        step: Option<PaymentCandidate>,
        local: &OnceLock<SupplyIndex>,
    ) -> Option<Vec<PaymentStep>> {
        let model = self.model;
        if model.coupled.is_none() && step.is_none() && mode == SearchMode::Feasibility {
            return self.independent(local).then(Vec::new);
        }
        let solve = |model: &PaymentModel| {
            if let Some(coupled) = &model.coupled {
                if mode == SearchMode::Feasibility
                    && self.policy == SourcePolicy::All
                    && self.counted.is_none()
                {
                    if let Some(payable) =
                        coupled.time_taps_payable(model, self.pool, self.obligations, step.as_ref())
                    {
                        debug_assert_eq!(
                            payable,
                            coupled
                                .search(
                                    self.pool.clone(),
                                    self.obligations.to_vec(),
                                    self.policy,
                                    step.clone(),
                                    mode
                                )
                                .is_some()
                        );
                        return payable.then(Vec::new);
                    }
                }
                if step.is_none()
                    && coupled.payment_shortfall(&model.sources, self.pool, self.obligations)
                {
                    return None;
                }
                return coupled.search(
                    self.pool.clone(),
                    self.obligations.to_vec(),
                    self.policy,
                    step.clone(),
                    mode,
                );
            }
            match step {
                Some(PaymentCandidate::Chosen(permanent)) => self.after_choice(model, permanent),
                Some(_) => None,
                None => model
                    .problem(self.pool, self.obligations)
                    .with_policy(self.policy)
                    .projected_plan(),
            }
        };
        if self.counted.is_none() && self.reservations.iter().all(Option::is_none) {
            return solve(model);
        }
        self.with_counted_taps(self.reserved_model(), solve)
    }

    fn after_choice(
        &self,
        model: &PaymentModel,
        permanent: PermanentId,
    ) -> Option<Vec<PaymentStep>> {
        let mut obligations = self.obligations.to_vec();
        let Some(Obligation::Choose(choice)) = obligations.first_mut() else {
            return None;
        };
        if choice.remaining == 0 {
            return None;
        }
        let mut resources = model.resources();
        let index = model
            .chosen_candidates(&resources, choice)
            .find(|index| model.sources[*index].permanent == permanent)?;
        *choice = choice.after_paying(index, &mut resources);
        let mut search = PaymentSearch::new(&obligations);
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::begin_plan(model.sources.len());
        let path = model.search_path(
            PaymentSearchState {
                resources,
                pool: self.pool.clone(),
                life: model.life,
                obligations,
                prefix: None,
                mana_abilities_closed: false,
            },
            self.policy,
            &mut search,
        );
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::end_plan(&path);
        path
    }

    pub(super) fn next_auto_step(
        &self,
        player: PlayerId,
        waterbends: bool,
        previous: Option<Box<PaymentCompletion>>,
        completion: &mut Option<Box<PaymentCompletion>>,
    ) -> Result<Option<Action>, AgentError> {
        let model = self.model;
        let cost = Obligation::mana_only(self.obligations)
            .filter(|_| !waterbends && model.coupled.is_none());
        if let (Some(cost), Some(mut saved)) = (cost, previous) {
            if saved.matches(player, cost, model, self.pool) {
                if let Some(step) = saved.remaining.next() {
                    let action = step.action(player);
                    debug_assert_eq!(action, self.next_auto_step(player, false, None, &mut None)?);
                    if let PaymentStep::Fixed(id) = step {
                        *completion = saved.after_tap(model, id);
                    }
                    return Ok(action);
                }
            }
        }
        let path = self
            .witness()
            .ok_or_else(|| AgentError("committed cost has no payment witness".into()))?;
        let next = if waterbends {
            // Mana abilities are activated before a tap pays (CR 601.2g-h),
            // wherever the witness names them.
            path.iter()
                .find(|step| {
                    matches!(
                        step,
                        PaymentStep::Fixed(_)
                            | PaymentStep::Activate(..)
                            | PaymentStep::ActivateCard(..)
                            | PaymentStep::Output(_)
                            | PaymentStep::PayLifeToAddMana
                    )
                })
                .or_else(|| path.iter().find(|step| !matches!(step, PaymentStep::Spend)))
        } else {
            path.first()
        };
        let next = next.ok_or_else(|| AgentError("committed payment has no next step".into()))?;
        let action = match next {
            PaymentStep::Spend => Some(Action::PayCost { player }),
            step => step.action(player),
        };
        if let (Some(cost), PaymentStep::Fixed(id)) = (cost, next) {
            // With only single-unit fixed taps and life-changing alternatives,
            // moving a fixed unit to the pool cannot enable a non-life match.
            // A required activation therefore keeps us on the same DFS branch.
            if matches!(
                path.iter()
                    .find(|step| !matches!(step, PaymentStep::Fixed(_))),
                Some(PaymentStep::Activate(..))
            ) && model.sources.iter().all(|s| {
                s.fixed.as_ref().is_none_or(|m| m.total() == 1)
                    && s.abilities.iter().all(|a| {
                        (a.life_delta != 0 || a.facts.life)
                            && matcher::fixed_fee_tap(a)
                            && a.cost.mana_value == 0
                            && a.graveyard_exile == 0
                            && a.outputs.iter().all(|output| output.total() == 1)
                    })
            }) {
                let tapped = *id;
                let mut saved = Box::new(PaymentCompletion {
                    player,
                    cost: cost.clone(),
                    pool: self.pool.clone(),
                    life: model.life,
                    life_colors: model.life_colors,
                    sources: model.sources.clone(),
                    tapped,
                    remaining: path.into_iter(),
                });
                saved.remaining.next();
                *completion = saved.after_tap(model, tapped);
            }
        }
        Ok(action)
    }

    pub(super) fn choose_auto_taps(
        &self,
        game: &Game,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<Vec<AutomaticTap>, AgentError> {
        let model = self.model;
        let path = self.witness();
        if model.coupled.is_some() {
            // A later source may depend on an earlier tap. Execute the witness in order.
            let path = path.ok_or_else(|| AgentError("not enough exact automatic mana".into()))?;
            return path
                .into_iter()
                .take_while(|step| !matches!(step, PaymentStep::Spend))
                .map(|step| match step {
                    PaymentStep::Fixed(source) => Ok(AutomaticTap::fixed(source)),
                    _ => Err(AgentError("unexpected step in fixed mana witness".into())),
                })
                .collect();
        }
        let Some(path) = path else {
            return game
                .automatic_choice_taps(player, cost, model)
                .ok_or_else(|| AgentError("not enough automatic mana".into()));
        };
        // The witness proved the cost payable; the choice selects
        // which fixed sources pay it. Only the payer's own hand and
        // permanents are read.
        let choice = model.choose_taps(
            self.pool,
            cost,
            &game.saved_obligations(player),
            &path,
            || game.source_reluctance(model),
            || game.payment_followups(player, cost, model),
        );
        Ok(choice
            .taps
            .into_iter()
            .map(|index| AutomaticTap::fixed(model.sources[index].permanent))
            .collect())
    }

    fn fixed_payable(&self) -> Option<bool> {
        let model = self.model;
        if self.counted.is_some()
            || self.reservations.iter().any(Option::is_some)
            || self.obligations.len() != 1
        {
            return None;
        }
        let scan = model.unmodified_scan()?;
        let payment = model.direct_shape(self.obligations, self.policy)?;
        scan.fixed_payable(self.pool, payment.cost, self.policy)
    }

    fn independent(&self, local: &OnceLock<SupplyIndex>) -> bool {
        self.resolve_payability(self.obligations, None, self.independent_match(local))
    }

    pub(super) fn independent_match(&self, local: &OnceLock<SupplyIndex>) -> Option<bool> {
        self.fixed_payable()
            .or_else(|| self.match_demand(self.obligations, None, local))
    }

    fn match_demand(
        &self,
        obligations: &[Obligation],
        pin: Option<PinnedActivation<'_>>,
        local: &OnceLock<SupplyIndex>,
    ) -> Option<bool> {
        let model = self.model;
        if let Some(PinnedActivation { ability, .. }) = pin {
            // A known output is not an optional tap node. Its full
            // mode can enter after the fee, even for a non-tapping
            // filter. Any further non-tapping activations are omitted
            // supply and prevent an unconditional NO.
            let supported = (ability.facts.counter_tap
                && self.reservations.iter().all(Option::is_none)
                || ability.source_departure.is_none()
                    && ability.counter_cost.is_none()
                    && !ability.facts.sacrifices)
                && !ability.facts.counters
                && !ability.facts.exhaust_closes_reuse
                && !ability.facts.unverified_suffix;
            if !supported {
                return None;
            }
        }
        let demand = Demand::new(model.life, obligations, self.policy, model.life_colors)?;
        if self.counted.is_none() {
            if let Some(answer) = demand.without_taps(self.pool) {
                return Some(answer);
            }
        }
        if model
            .unmodified_scan()
            .and_then(|scan| scan.tap_ceiling)
            .is_some_and(|ceiling| demand.exceeds_taps(self.pool, ceiling))
        {
            return Some(false);
        }
        // The gross ceiling counts both units of a filter.
        // Life substitutions can also pay a filter's fee.
        if let [Obligation::Pay {
            cost,
            taps: Taps::None,
        }] = obligations
        {
            if model.life_colors == 0
                && model.unmodified_scan().is_some_and(|scan| {
                    scan.activation_facts.counter_tap && scan.tap_ceiling.is_some()
                })
                && CoupledPayment::net_shortfall(&model.sources, self.pool, cost)
            {
                return Some(false);
            }
        }
        // The index can exclude a tap, but a reservation may remove
        // only the mining ability and leave a granted Swamp tap.
        for reservation in self.reservations.into_iter().flatten() {
            if !reservation.taps()
                && model.sources.iter().any(|source| {
                    source.permanent == reservation.permanent()
                        && source.abilities.iter().any(|a| a.facts.counter_tap)
                })
            {
                return None;
            }
        }
        let [first, second] = self
            .reservations
            .map(|r| r.filter(|r| r.taps()).map(SourceReservation::permanent));
        let pinned = pin
            .filter(|p| p.ability.tap_source)
            .map(|p| p.source.permanent);
        model.supply(self.policy, local).payable(
            self.pool,
            &demand,
            [first, second, pinned],
            self.counted,
        )
    }

    pub(super) fn counted_choices(
        &self,
        candidates: &'a [PermanentId],
        count: usize,
    ) -> Vec<PermanentId> {
        let model = self.model;
        // Share one matching per supply class. Unknown answers still run
        // the exact query for each offered identity.
        let matched = (model.coupled.is_none() && self.reservations.iter().all(Option::is_none))
            .then(|| Demand::new(model.life, self.obligations, self.policy, model.life_colors))
            .flatten()
            .map(|demand| {
                model
                    .supply(self.policy, &OnceLock::new())
                    .counted_choices(self.pool, &demand, candidates, count)
            });
        candidates
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, id)| {
                let question = Self {
                    counted: Some(CountedTaps {
                        candidates,
                        count,
                        selected: Some(id),
                    }),
                    ..self.clone()
                };
                let payable = if let Some(matched) = &matched {
                    question.resolve_payability(self.obligations, None, matched[i])
                } else {
                    question.is_feasible()
                };
                payable.then_some(id)
            })
            .collect()
    }

    fn resolve_payability(
        &self,
        obligations: &[Obligation],
        pin: Option<PinnedActivation<'_>>,
        matched: Option<bool>,
    ) -> bool {
        if let Some(answer) = matched {
            debug_assert!(
                self.model.sources.len() > 8
                    || answer == self.exact_payable(obligations, pin, true),
                "matched payment differs from exact search for {obligations:?}"
            );
            answer
        } else {
            self.exact_payable(obligations, pin, false)
        }
    }

    // CR 601.2g–h, 602.2b. Only a lone mana spend can reuse the
    // unreserved supply. Verification always applies the reservation.
    fn reservation_use(&self) -> ReservationUse<'_> {
        let [Some(SourceReservation::Owed {
            permanent,
            tap,
            leaves,
        }), None] = self.reservations
        else {
            return ReservationUse::Apply;
        };
        if self.counted.is_some()
            || !matches!(
                self.obligations,
                [Obligation::Pay {
                    taps: Taps::None,
                    ..
                }]
            )
        {
            return ReservationUse::Apply;
        }
        let sources = &self.model.sources;
        // An inert source only matters if an ability can choose it as a cost.
        if sources.iter().all(|source| {
            (source.permanent != permanent || source.fixed.is_none() && source.abilities.is_empty())
                && source
                    .abilities
                    .iter()
                    .all(|ability| ability.chosen.is_none())
        }) {
            return ReservationUse::Ignore;
        }
        // A source without fixed mana cannot change the direct answer.
        // Check whether a cached witness used it before repeating search.
        if tap
            && leaves
            && self.model.cache.is_some()
            && sources
                .iter()
                .any(|source| source.permanent != permanent && !source.abilities.is_empty())
        {
            if let Some(owed) = sources
                .iter()
                .find(|source| source.permanent == permanent && source.fixed.is_none())
            {
                return ReservationUse::CheckWitness(owed);
            }
        }
        ReservationUse::Apply
    }

    fn reserved_model(&self) -> PaymentModel<'a> {
        let mut model = self.model.clone();
        for reservation in self.reservations.into_iter().flatten() {
            model.reserve(reservation);
        }
        model
    }

    fn exact_payable(
        &self,
        obligations: &[Obligation],
        pin: Option<PinnedActivation<'_>>,
        verify: bool,
    ) -> bool {
        let reservation = if verify || pin.is_some() {
            ReservationUse::Apply
        } else {
            self.reservation_use()
        };
        let mut model = match reservation {
            ReservationUse::Apply => self.reserved_model(),
            ReservationUse::Ignore | ReservationUse::CheckWitness(_) => self.model.clone(),
        };
        if let Some(PinnedActivation {
            index,
            source,
            ability,
        }) = pin
        {
            // A source that leaves with the activation cannot be tapped later.
            model.reserve_mana_activation(
                source.permanent,
                ability.tap_source || ability.source_departure.is_some(),
                ability.source_departure.is_some(),
                ability.counter_cost.map(|cost| (cost.kind, cost.amount)),
            );
            if ability.limited {
                Arc::make_mut(&mut model.sources)[index]
                    .abilities
                    .retain(|a| a.kind != ability.kind);
            }
        }

        let payable = |model: &PaymentModel| {
            if verify {
                return model
                    .search(self.pool.clone(), obligations.to_vec(), self.policy)
                    .is_some();
            }
            // The index omits fixed bundles. With one spending purpose we
            // can sum their usable mana, even beside a generic help split.
            // On a mixed board that sum proves only YES.
            let mana = match obligations.split_last() {
                Some((Obligation::PayLife(cost), mana))
                    if cost.permits(model.life_colors) && model.life.can_pay(cost.amount) =>
                {
                    mana
                }
                _ => obligations,
            };
            if let Some(direct) = model
                .direct_shape(mana, self.policy)
                .filter(|direct| model.direct_split_is_fungible(self.pool, direct))
            {
                let paid = model.direct_payable(self.pool, &direct);
                if paid
                    || !self.policy.allows_activations()
                    || model
                        .sources
                        .iter()
                        .all(|source| source.abilities.is_empty())
                {
                    return paid;
                }
            }
            #[cfg(feature = "benchmark")]
            crate::benchmark_payments::begin_plan(model.sources.len());
            let search = |board: &PaymentModel| {
                board.cached_search(self.pool.clone(), obligations.to_vec(), self.policy)
            };
            let mut path = search(model);
            if let ReservationUse::CheckWitness(owed) = reservation {
                // Reserving can only remove options. A failed search stays
                // failed, and a witness avoiding the owed object still works.
                let uses_owed = path.as_ref().is_some_and(|steps| {
                    steps.iter().any(|step| match step {
                        PaymentStep::Fixed(id)
                        | PaymentStep::Activate(id, _)
                        | PaymentStep::Waterbend(id)
                        | PaymentStep::Convoke(id) => *id == owed.permanent,
                        PaymentStep::Choose(object) => *object == owed.object,
                        PaymentStep::ActivateCard(..)
                        | PaymentStep::Spend
                        | PaymentStep::Output(_)
                        | PaymentStep::PayLife(_)
                        | PaymentStep::PayLifeToAddMana => false,
                    })
                });
                if uses_owed {
                    path = search(&self.reserved_model());
                }
            }
            #[cfg(feature = "benchmark")]
            crate::benchmark_payments::end_plan(&path);
            #[cfg(debug_assertions)]
            if !matches!(reservation, ReservationUse::Apply) {
                let reserved = self.reserved_model().search(
                    self.pool.clone(),
                    obligations.to_vec(),
                    self.policy,
                );
                if matches!(reservation, ReservationUse::Ignore) {
                    debug_assert_eq!(path, reserved);
                } else {
                    debug_assert_eq!(path.is_some(), reserved.is_some());
                }
            }
            path.is_some()
        };
        self.with_counted_taps(model, |model| payable(model).then_some(()))
            .is_some()
    }

    fn with_counted_taps<T>(
        &self,
        mut model: PaymentModel<'a>,
        payable: impl Fn(&PaymentModel<'a>) -> Option<T>,
    ) -> Option<T> {
        let Some(counted) = self.counted else {
            return payable(&model);
        };
        fn reserve_taps<'a, T>(
            model: &PaymentModel<'a>,
            remaining: usize,
            candidates: &[PermanentId],
            payable: &impl Fn(&PaymentModel<'a>) -> Option<T>,
        ) -> Option<T> {
            if remaining == 0 {
                return payable(model);
            }
            if candidates.len() < remaining {
                return None;
            }
            (0..=candidates.len() - remaining).find_map(|i| {
                let mut model = model.clone();
                model.reserve(SourceReservation::owed(candidates[i], true, false));
                reserve_taps(&model, remaining - 1, &candidates[i + 1..], payable)
            })
        }
        let mut candidates: Vec<_> = counted
            .candidates
            .iter()
            .copied()
            .filter(|id| {
                model
                    .sources
                    .iter()
                    .any(|source| source.permanent == *id && source.untapped)
            })
            .collect();
        let mut remaining = counted.count;
        if let Some(id) = counted.selected {
            let index = candidates.iter().position(|candidate| *candidate == id)?;
            if remaining == 0 {
                return None;
            }
            candidates.remove(index);
            model.reserve(SourceReservation::owed(id, true, false));
            remaining -= 1;
        }
        reserve_taps(&model, remaining, &candidates, &payable)
    }
}

impl PaymentCompletion {
    fn matches(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        model: &PaymentModel,
        pool: &Mana,
    ) -> bool {
        // The scan may omit tapped lands. Only tap abilities were admitted,
        // so compare the remaining usable sources in exact search order.
        self.player == player
            && self.cost == *cost
            && self.pool == *pool
            && self.life == model.life
            && self.life_colors == model.life_colors
            && model
                .sources
                .iter()
                .all(|s| s.untapped || s.abilities.iter().all(|a| a.tap_source))
            && self
                .sources
                .iter()
                .filter(|s| s.untapped && s.permanent != self.tapped)
                .eq(model.sources.iter().filter(|s| s.untapped))
    }

    fn after_tap(
        mut self: Box<Self>,
        model: &PaymentModel,
        tapped: PermanentId,
    ) -> Option<Box<Self>> {
        let output = model
            .sources
            .iter()
            .find(|s| s.permanent == tapped)?
            .fixed
            .as_ref()?;
        self.sources.clone_from(&model.sources);
        self.tapped = tapped;
        self.pool.add(output);
        Some(self)
    }
}
