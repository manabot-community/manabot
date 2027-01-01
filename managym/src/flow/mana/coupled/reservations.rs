use super::*;
use crate::flow::payment::PaymentProgress;
use crate::state::card::CardType;
use crate::state::player::PlayerConfig;

const PLAYER: PlayerId = PlayerId(0);
const COUNTER: CounterKind = CounterKind::Charge;

fn board() -> (Game, PermanentId, PermanentId) {
    let mut game = Game::new(
        ["payer", "opponent"]
            .map(|name| {
                PlayerConfig::new(
                    name,
                    [
                        ("Forest".into(), 38),
                        ("Gray Ogre".into(), 1),
                        ("Llanowar Elves".into(), 1),
                    ]
                    .into(),
                )
            })
            .to_vec(),
        364,
        false,
    );
    game.keep_opening_hands();
    let source = game
        .scenario_force_battlefield(PLAYER, "Forest", true)
        .unwrap();
    let creature = game
        .scenario_force_battlefield(PLAYER, "Gray Ogre", true)
        .unwrap();
    let object = game.permanent_object(source).unwrap();
    game.state[object].activated_abilities = vec![counter_ability()];
    game.state.change_counters(source, COUNTER, 2);
    (game, source, creature)
}

fn counter_ability() -> ActivatedAbilityDefinition {
    ActivatedAbilityDefinition {
        costs: vec![PaymentCost::remove_counters(COUNTER, 1)],
        effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
        ..Default::default()
    }
}

fn sacrificing_ability() -> ActivatedAbilityDefinition {
    let mut ability = counter_ability();
    ability.costs.push(PaymentCost::Sacrifice(SacrificeCost {
        count: 1,
        predicate: CardPredicate::card_type(CardType::Creature),
        another: true,
        attached_to_source: false,
        distinct_names: false,
    }));
    ability
}

fn model(game: &Game, tapped_return: Option<TappedReturn>) -> PaymentModel<'_> {
    // Force the coupled path independently of the fixture's mana arithmetic.
    PaymentModel::for_cost(
        game,
        PLAYER,
        None,
        HelpSource::Fixed(Help::default()),
        game.current_hand_mana(PLAYER),
        Some(GraveyardExile::count(
            CardPredicate::default(),
            0,
            None,
            None,
        )),
        tapped_return,
        false,
    )
}

fn search<'a, 'game>(payment: &'a CoupledPayment<'game>) -> CoupledSearch<'a, 'game> {
    CoupledSearch {
        mode: SearchMode::Feasibility,
        payment,
        policy: SourcePolicy::All,
        prefix_taps: None,
        reserved_graveyard: payment.game.reserved_graveyard_exiles(),
        failed: CoupledMemoTable::default(),
    }
}

#[test]
fn pooled_mana_only_finishes_the_last_payable_cost() {
    let (mut game, _, _) = board();
    game.state
        .mana_pool_mut(PLAYER)
        .add(&Mana::parse("R"), None);
    let root = model(&game, None);
    let payment = root.coupled.as_deref().unwrap();
    for (costs, payable) in [
        (&["R"][..], true),
        (&["U"], false),
        (&["R", "R"], false),
        (&["R", "G"], true),
    ] {
        let owed: Vec<_> = costs
            .iter()
            .map(|cost| Obligation::mana(ManaCost::parse(cost)))
            .collect();
        for mode in [SearchMode::Feasibility, SearchMode::Witness] {
            let mut probe = search(payment);
            probe.mode = mode;
            let path = probe.visit(fork_for_payment(&game), &owed, None);
            assert_eq!(path.is_some(), payable, "{costs:?}");
        }
    }
}

fn available_on_fork(
    payment: &CoupledPayment<'_>,
    fork: &Game,
    source: PermanentId,
) -> Option<i32> {
    let help = payment.help.live(fork, payment.player);
    let (model, _) = search(payment).reserved_model(fork, &[], help);
    available(&model, source)
}

fn available(model: &PaymentModel<'_>, source: PermanentId) -> Option<i32> {
    model
        .sources
        .iter()
        .find(|s| s.permanent == source)?
        .abilities
        .iter()
        .find_map(|ability| ability.counter_cost.map(|cost| cost.available))
}

fn announced(game: &Game, source: PermanentId, stage: CostStage) -> Payment {
    let ability = game.characteristics(source).activated_abilities[0].clone();
    Payment {
        operation: Operation::activation(
            ActivationSource::Permanent(source),
            0,
            Box::new(ability),
            0,
        ),
        owed: vec![CostComponent::mana(ManaCost::parse("G"))],
        receipt: PaymentReceipt::default(),
        stage,
        evidence_batches: Vec::new(),
    }
}

fn progress() -> PaymentProgress {
    PaymentProgress::new(
        PLAYER,
        vec![CostComponent::mana(ManaCost::parse("G"))],
        vec![],
        vec![],
    )
}

fn spending(player: PlayerId, completion: SpendCompletion) -> Decision {
    Decision::ManaSpend {
        player,
        cost: ManaCost::parse("G"),
        spent: PaymentReceipt::default(),
        completion: Box::new(completion),
    }
}

fn suspend(game: &mut Game, decision: Decision) {
    *game.state.suspended_decision_mut() = Some(SuspendedResolution {
        execution: Frame::new(PLAYER, Vec::new()).into(),
        decision,
    });
}

fn upfront(
    source: PermanentId,
    activation: ManaUpfrontActivation,
    resume: Option<Decision>,
) -> Decision {
    Decision::ManaUpfront {
        player: PLAYER,
        permanent: source,
        ability_index: 0,
        tap_remaining: 0,
        departure_remaining: 0,
        activation: Box::new(activation),
        resume: resume.map(Box::new),
    }
}

fn finish_upfront(fork: &mut Game) {
    let caller = fork.state.suspended_decision_mut().take().unwrap();
    complete_upfront(fork, caller).unwrap();
}

#[test]
fn caller_counters_are_reserved_once_before_and_after_upfront() {
    for announced_caller in [false, true] {
        let (mut game, source, creature) = board();
        let object = game.permanent_object(source).unwrap();
        let caller = if announced_caller {
            let mut payment = announced(&game, source, CostStage::ManaAbilities);
            payment
                .owed
                .push(CostComponent::RemoveSourceCounters(COUNTER, 1));
            spending(PLAYER, SpendCompletion::Announced(payment))
        } else {
            let mut progress = progress();
            progress
                .receipt
                .contribute(object, How::CounterRemoved(COUNTER), Toward::Printed);
            Decision::Payment(progress)
        };
        let ability = ActivatedAbilityDefinition {
            costs: vec![PaymentCost::source(How::Tapped)],
            effects: vec![Effect::add_mana(Mana::parse("G"))].into(),
            ..Default::default()
        };
        let activation = ManaUpfrontActivation::new(ManaCost::default(), &ability);
        suspend(&mut game, upfront(creature, activation, Some(caller)));
        let root = model(&game, None);
        let coupled = root.coupled.as_deref().unwrap();
        assert_eq!(
            coupled
                .reservations
                .iter()
                .filter(|reservation| { matches!(reservation, SourceReservation::Counters { .. }) })
                .count(),
            1,
        );
        assert_eq!(available(&root, source), Some(1));

        let mut fork = game.fork_unobserved();
        assert_eq!(available_on_fork(coupled, &fork, source), Some(1));
        finish_upfront(&mut fork);
        assert_eq!(available_on_fork(coupled, &fork, source), Some(1));
    }
}

#[test]
fn closed_announced_spend_stays_closed_after_fork_pops_it() {
    let (mut game, source, _) = board();
    let payment = announced(&game, source, CostStage::Costs);
    assert!(!game.awaiting_return_needs_tap(PLAYER, &payment));
    suspend(
        &mut game,
        spending(PLAYER, SpendCompletion::Announced(payment)),
    );
    let root = model(&game, None);
    let coupled = root.coupled.as_deref().unwrap();

    let mut fork = game.fork_unobserved();
    assert!(coupled.tapped_return.is_none());
    assert!(coupled.tapped_return_holds(&fork, |_| true));
    assert_eq!(available_on_fork(coupled, &fork, source), None);
    *fork.state.suspended_decision_mut() = None;
    assert_eq!(available_on_fork(coupled, &fork, source), None);
}

#[test]
fn upfront_reservations_follow_the_board_through_commit() {
    let (mut game, source, creature) = board();
    let sacrifice = game.permanent_object(creature).unwrap();
    let mut activation = ManaUpfrontActivation::new(ManaCost::default(), &sacrificing_ability());
    activation
        .chosen
        .contribute(sacrifice, How::Sacrificed, Toward::Printed);
    suspend(&mut game, upfront(source, activation, None));
    let root = model(&game, None);
    let coupled = root.coupled.as_deref().unwrap();
    assert!(coupled.reservations.is_empty());
    assert_eq!(available(&root, source), Some(1));

    let mut fork = game.fork_unobserved();
    assert_eq!(available_on_fork(coupled, &fork, source), Some(1));
    finish_upfront(&mut fork);
    assert!(fork.state.permanent_of(sacrifice).is_none());
    assert_eq!(available_on_fork(coupled, &fork, source), Some(1));
}

#[test]
fn tapped_return_cannot_use_the_upfront_sacrifice() {
    let (mut game, source, creature) = board();
    game.tap_permanent(creature, true, None);
    let sacrifice = game.permanent_object(creature).unwrap();
    let mut activation = ManaUpfrontActivation::new(ManaCost::default(), &sacrificing_ability());
    activation
        .chosen
        .contribute(sacrifice, How::Sacrificed, Toward::Printed);
    suspend(&mut game, upfront(source, activation, None));
    let mut payment = announced(&game, source, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(1, false));
    assert!(game.awaiting_return_needs_tap(PLAYER, &payment));
    let root = model(&game, game.announced_tapped_return(&payment));
    let coupled = root.coupled.as_deref().unwrap();
    let mut fork = game.fork_unobserved();
    assert!(!coupled.tapped_return_holds(&fork, |_| true));
    assert!(!root.problem(&Mana::default(), &[]).is_feasible());
    finish_upfront(&mut fork);
    assert!(!coupled.tapped_return_holds(&fork, |_| true));
    let completed = model(&fork, coupled.tapped_return.clone());
    assert!(!completed
        .problem(&fork.pooled_mana(PLAYER), &[])
        .is_feasible());
}

fn tapped_return_cost(count: usize, another: bool) -> CostComponent {
    CostComponent::ReturnToHand(
        SacrificeCost {
            count,
            predicate: CardPredicate::card_type(CardType::Creature)
                .with(|fields| fields.tapped = true),
            another,
            attached_to_source: false,
            distinct_names: false,
        },
        Toward::Printed,
    )
}

fn assert_tapped_return_availability(game: &mut Game, payment: &Payment, holds: bool) {
    assert_eq!(game.awaiting_return_needs_tap(PLAYER, payment), !holds);
    game.pending_choice = Some(PendingChoice::Pay {
        player: PLAYER,
        payment: Box::new(payment.clone()),
    });
    let root = model(game, game.announced_tapped_return(payment));
    let coupled = root.coupled.as_deref().unwrap();
    assert_eq!(coupled.tapped_return_holds(game, |_| true), holds);
}

#[test]
fn tapped_return_requires_the_full_count() {
    let (mut game, source, creature) = board();
    let second = game
        .scenario_force_battlefield(PLAYER, "Llanowar Elves", true)
        .unwrap();
    game.tap_permanent(creature, true, None);
    let mut payment = announced(&game, source, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(2, false));
    assert_tapped_return_availability(&mut game, &payment, false);
    game.tap_permanent(second, true, None);
    assert_tapped_return_availability(&mut game, &payment, true);
}

#[test]
fn tapped_return_excludes_its_source_when_it_requires_another_creature() {
    let (mut game, _, creature) = board();
    let second = game
        .scenario_force_battlefield(PLAYER, "Llanowar Elves", true)
        .unwrap();
    let object = game.permanent_object(creature).unwrap();
    game.state[object].activated_abilities = vec![counter_ability()];
    game.tap_permanent(creature, true, None);
    let mut payment = announced(&game, creature, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(1, true));
    assert_tapped_return_availability(&mut game, &payment, false);
    game.tap_permanent(second, true, None);
    assert_tapped_return_availability(&mut game, &payment, true);
}

#[test]
fn tapped_return_excludes_pending_payment_departures() {
    let (mut game, source, creature) = board();
    let object = game.permanent_object(creature).unwrap();
    game.state[object].activated_abilities = vec![counter_ability()];
    game.tap_permanent(creature, true, None);

    let mut payment = announced(&game, creature, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(1, false));
    assert_tapped_return_availability(&mut game, &payment, true);
    payment.owed.push(CostComponent::Source(How::Sacrificed));
    assert_tapped_return_availability(&mut game, &payment, false);

    let mut payment = announced(&game, source, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(1, false));
    payment
        .owed
        .push(CostComponent::Grantor(object, How::Exiled));
    assert_tapped_return_availability(&mut game, &payment, false);

    payment.owed.pop();
    for how in [How::Sacrificed, How::Returned, How::Exiled] {
        payment.receipt = PaymentReceipt::default();
        payment.receipt.contribute(object, how, Toward::Printed);
        assert_tapped_return_availability(&mut game, &payment, false);
    }
}

#[test]
fn root_and_fork_close_mana_abilities_only_for_the_closed_caller_owner() {
    for caller in ["pending", "announced", "payment", "resolution"] {
        for player in [PLAYER, PlayerId(1)] {
            let (mut game, source, creature) = board();
            let payment = announced(&game, source, CostStage::Costs);
            let mut progress = progress();
            progress.player = player;
            progress.receipt.contribute(
                game.permanent_object(creature).unwrap(),
                How::Tapped,
                Toward::Waterbend,
            );
            match caller {
                "pending" => {
                    game.pending_choice = Some(PendingChoice::Pay {
                        player,
                        payment: Box::new(payment),
                    })
                }
                "announced" => suspend(
                    &mut game,
                    spending(player, SpendCompletion::Announced(payment)),
                ),
                "payment" => suspend(&mut game, Decision::Payment(progress)),
                "resolution" => suspend(
                    &mut game,
                    spending(player, SpendCompletion::Resolution(progress)),
                ),
                _ => unreachable!(),
            }
            let closed = player == PLAYER;
            let root = model(&game, None);
            let coupled = root.coupled.as_deref().unwrap();
            assert_eq!(
                coupled.mana_abilities_closed, closed,
                "{caller}, {player:?}"
            );
            let expected = (!closed).then_some(2);
            assert_eq!(available(&root, source), expected, "{caller}, {player:?}");
            let fork = game.fork_unobserved();
            assert_eq!(
                available_on_fork(coupled, &fork, source),
                expected,
                "{caller}, {player:?}"
            );
        }
    }
}

#[test]
fn closed_announced_callers_prune_fixed_creature_taps_while_awaiting_a_tapped_return() {
    for pending in [true, false] {
        let (mut game, source, return_candidate) = board();
        let land = game
            .scenario_force_battlefield(PLAYER, "Forest", true)
            .unwrap();
        let creature = game
            .scenario_force_battlefield(PLAYER, "Llanowar Elves", true)
            .unwrap();
        let mut payment = announced(&game, source, CostStage::Costs);
        payment.owed.push(tapped_return_cost(1, false));
        if pending {
            game.pending_choice = Some(PendingChoice::Pay {
                player: PLAYER,
                payment: Box::new(payment),
            });
        } else {
            suspend(
                &mut game,
                spending(PLAYER, SpendCompletion::Announced(payment)),
            );
        }
        for return_available in [false, true] {
            if return_available {
                game.tap_permanent(return_candidate, true, None);
            }
            let root = model(&game, None);
            let has_fixed = |id| {
                root.sources
                    .iter()
                    .any(|source| source.permanent == id && source.fixed.is_some())
            };
            assert!(
                has_fixed(land),
                "pending={pending}, return_available={return_available}"
            );
            assert_eq!(has_fixed(creature), return_available, "pending={pending}");
        }
    }
}

fn memo_board() -> (Game, PermanentId) {
    use crate::state::ability::{AbilitySet, AbilitySlot};
    let (mut game, source, _) = board();
    let object = game.permanent_object(source).unwrap();
    let set = AbilitySet::Printed(game.state[object].definition_id);
    let permanent = game.state.permanents[source].as_mut().unwrap();
    let mut ability = counter_ability();
    ability.restrictions.once_only = true;
    permanent.record_activation((set, AbilitySlot::Activated(1)), &ability);
    permanent.record_activation((set, AbilitySlot::Activated(0)), &ability);
    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
        for seat in [PLAYER, PlayerId(1)] {
            for _ in 0..2 {
                let id = game.state.zones.top(ZoneType::Library, seat).unwrap();
                game.state.place_object(id, seat, zone);
                if zone == ZoneType::Graveyard {
                    game.state
                        .turn
                        .graveyard_arrivals
                        .push((id, GraveyardArrival::Other));
                }
            }
        }
    }
    game.state
        .turn
        .graveyard_arrivals
        .make_mut()
        .sort_unstable_by(|a, b| b.cmp(a));
    game.state.mana_pool_mut(PLAYER).add(
        &Mana::restricted_to(
            crate::state::mana::ManaRestriction::ExceptNonartifactSpells,
            [0, 0, 0, 0, 0, 1],
        ),
        None,
    );
    suspend(
        &mut game,
        Decision::EachPlayerMay {
            player: PLAYER,
            accepting: vec![PLAYER],
            effects: vec![],
        },
    );
    (game, source)
}

#[test]
fn memo_normalizes_order_and_preserves_resource_identity() {
    let (game, source) = memo_board();
    let mut table = CoupledMemoTable::default();
    let owed = [Obligation::Exile(1)];
    let hash = table.miss(&game, PLAYER, &owed, None).unwrap();
    // A descendant can overwrite all the scratch buffers before insertion.
    let (child, _, _) = board();
    assert!(table.miss(&child, PLAYER, &[], None).is_some());
    table.record(hash, &game, PLAYER, &owed, None);
    let mut reordered = game.clone();
    for zone in [ZoneType::Graveyard, ZoneType::Exile] {
        for seat in [PLAYER, PlayerId(1)] {
            reordered.state.zones.swap(zone, seat, 0, 1);
        }
    }
    reordered.state.turn.graveyard_arrivals.make_mut().reverse();
    assert!(table.miss(&reordered, PLAYER, &owed, None).is_none());
    assert!(table.miss(&game, PLAYER, &owed, None).is_none());
    assert!(table.miss(&game, PLAYER, &owed, Some(0)).is_some());
    assert!(table.miss(&game, PLAYER, &[], None).is_some());
    use crate::state::ability::{AbilitySet, AbilitySlot};
    let object = reordered.permanent_object(source).unwrap();
    let set = AbilitySet::Printed(reordered.state[object].definition_id);
    let permanent = reordered.state.permanents[source].as_mut().unwrap();
    permanent.record_chosen_mode((set, AbilitySlot::Activated(0)), 9, false);
    assert!(table.miss(&reordered, PLAYER, &owed, None).is_some());
    reordered.state.permanents[source]
        .as_mut()
        .unwrap()
        .ability_history = None;
    assert!(table.miss(&reordered, PLAYER, &owed, None).is_some());
    let mut unrestricted = game.clone();
    let pool = unrestricted.state.mana_pool_mut(PLAYER);
    *pool = ManaPool::default();
    pool.add(&Mana::parse("C"), None);
    assert!(table.miss(&unrestricted, PLAYER, &owed, None).is_some());
}

#[test]
fn memo_hash_separates_nested_sources_x_and_split_progress() {
    use crate::flow::resolution::ManaSplit;

    let (game, first, second) = board();
    let mut table = CoupledMemoTable::default();
    let mut hashes = std::collections::HashSet::new();
    for (source, x, color) in [(first, 2, 0), (second, 2, 0), (first, 3, 0), (first, 2, 1)] {
        let mut fork = game.fork_unobserved();
        let mut fee = ManaUpfrontActivation::new(ManaCost::parse("1"), &counter_ability());
        fee.announced_x = Some(x);
        let colors = [Color::Blue, Color::Red].into_iter().collect();
        let mut split = ManaSplit::new(2, &colors, &None);
        split.pick(color).unwrap();
        suspend(
            &mut fork,
            Decision::ManaChoice {
                player: PLAYER,
                choices: vec![],
                production: ManaProduction::Split {
                    source: None,
                    tapped: None,
                    then: vec![],
                    split: Box::new(split),
                },
                resume: Some(Box::new(upfront(source, fee, None))),
            },
        );
        let hash = table.miss(&fork, PLAYER, &[], None).unwrap();
        assert!(hashes.insert(hash));
        table.record(hash, &fork, PLAYER, &[], None);
        assert!(table
            .miss(&fork.fork_unobserved(), PLAYER, &[], None)
            .is_none());
    }
}

#[test]
fn memo_distinguishes_colliding_callers() {
    let (first, _) = memo_board();
    let mut second = first.clone();
    suspend(
        &mut second,
        Decision::EachPlayerMay {
            player: PLAYER,
            accepting: vec![PlayerId(1)],
            effects: vec![],
        },
    );
    let mut third = first.clone();
    *third.state.suspended_decision_mut() = None;
    let mut table = CoupledMemoTable::default();
    let hash = table.miss(&first, PLAYER, &[], None).unwrap();
    table.record(hash, &first, PLAYER, &[], None);
    assert_eq!(table.miss(&second, PLAYER, &[], None), Some(hash));
    table.record(hash, &second, PLAYER, &[], None);
    assert!(table.miss(&third, PLAYER, &[], None).is_some());
    assert_eq!(table.miss(&first, PLAYER, &[], None), None);
    assert_eq!(table.miss(&second, PLAYER, &[], None), None);
}

#[cfg(feature = "benchmark")]
#[test]
#[ignore = "process-wide allocation counter, run alone with --test-threads 1"]
fn warmed_memo_probes_allocate_nothing() {
    let (game, _) = memo_board();
    let mut table = CoupledMemoTable::default();
    let owed = [Obligation::Exile(1)];
    let hash = table.miss(&game, PLAYER, &owed, None).unwrap();
    table.record(hash, &game, PLAYER, &owed, None);
    for prefix in [None, Some(0)] {
        crate::allocator::start();
        for _ in 0..16 {
            assert_eq!(
                table.miss(&game, PLAYER, &owed, prefix).is_some(),
                prefix.is_some()
            );
        }
        assert_eq!(crate::allocator::stop(), (0, 0));
    }
}

#[test]
fn failed_spend_remembers_the_unspent_board_and_full_cost() {
    let (mut game, _, _) = board();
    game.state
        .mana_pool_mut(PLAYER)
        .add(&Mana::parse("R"), None);
    let root = model(&game, None);
    let mut search = search(root.coupled.as_deref().unwrap());
    let owed = ["R", "U"].map(|cost| Obligation::mana(ManaCost::parse(cost)));
    assert!(search.visit(fork_for_payment(&game), &owed, None).is_none());
    assert_cached_failure(&mut search, &game, &owed, None);
    let result = search.visit(fork_for_payment(&game), &owed[..1], None);
    assert!(result.is_some());
}

fn assert_cached_failure(
    search: &mut CoupledSearch<'_, '_>,
    game: &Game,
    owed: &[Obligation],
    producer: Option<&ManaProducer<'_>>,
) {
    let root = search.payment.game;
    let counts = || root.payment_cache.borrow().coupled.clone();
    let before = counts();
    #[cfg(feature = "benchmark")]
    let forks = crate::benchmark_payments::snapshot().coupled_forks;
    let result = search.visit(game.fork_unobserved(), owed, producer);
    assert!(result.is_none());
    let after = counts();
    #[cfg(feature = "benchmark")]
    assert_eq!(crate::benchmark_payments::snapshot().coupled_forks, forks);
    assert_eq!(after.states, before.states);
    assert_eq!(after.source_models, before.source_models);
    assert_eq!(after.memo_hits, before.memo_hits + 1);
}

#[test]
fn failed_upfront_remembers_the_caller_and_prefix() {
    for fee in ["R", ""] {
        let (mut game, source, _) = board();
        game.state
            .mana_pool_mut(PLAYER)
            .add(&Mana::parse("R"), None);
        let mut activation = ManaUpfrontActivation::new(ManaCost::parse(fee), &counter_ability());
        if fee.is_empty() {
            activation.life = 100.into();
        }
        suspend(&mut game, upfront(source, activation, None));
        let root = model(&game, None);
        let mut search = search(root.coupled.as_deref().unwrap());
        search.prefix_taps = Some(0);
        let owed = [Obligation::mana(ManaCost::parse("U"))];
        assert!(search.visit(game.fork_unobserved(), &owed, None).is_none());
        assert_cached_failure(&mut search, &game, &owed, None);
    }
}

#[test]
fn failed_producer_remembers_the_replayed_output_choice() {
    let (mut game, permanent, _) = board();
    let object = game.permanent_object(permanent).unwrap();
    game.state[object].activated_abilities[0].effects =
        vec![Effect::mana_choice(["G", "R"].map(Mana::parse))].into();
    let producer = ManaProducer {
        before: &game,
        permanent,
        ability: 0,
    };
    let choice = producer.output_choice(PLAYER).unwrap();
    assert!(
        matches!(&choice.state.suspended_decision.as_ref().unwrap().decision,
        Decision::ManaChoice { choices, .. } if choices.len() == 2)
    );
    let root = model(&game, None);
    let mut search = search(root.coupled.as_deref().unwrap());
    let owed = [Obligation::mana(ManaCost::parse("U"))];
    assert!(search.visit(choice, &owed, Some(&producer)).is_none());
    let replay = producer.output_choice(PLAYER).unwrap();
    assert_cached_failure(&mut search, &replay, &owed, Some(&producer));
}

#[test]
fn successful_life_payment_freezes_only_failed_branches() {
    let (mut game, source, _) = board();
    game.scenario_force_battlefield(PLAYER, "Llanowar Elves", true)
        .unwrap();
    // Needing a tapped creature keeps the pure solver from paying life.
    let mut payment = announced(&game, source, CostStage::ManaAbilities);
    payment.owed.push(tapped_return_cost(1, false));
    let root = model(&game, game.announced_tapped_return(&payment));
    let mut search = search(root.coupled.as_deref().unwrap());
    let owed = [
        Obligation::PayLife(1.into()),
        Obligation::mana(ManaCost::parse("G")),
    ];
    let mut input = Some(game.fork_unobserved());
    let before = memo::FREEZES.get();
    assert!(search.visit_board(&mut input, &owed, None).is_some());
    assert_eq!(
        input.unwrap().state.players[PLAYER.0].life,
        game.state.players[PLAYER.0].life - 1
    );
    assert_eq!(memo::FREEZES.get() - before, search.failed.len());
}

#[test]
fn failed_life_payment_remembers_each_unchanged_obligation_tail() {
    let (game, _, _) = board();
    let root = model(&game, None);
    let mut search = search(root.coupled.as_deref().unwrap());
    let owed = [
        Obligation::Exile(1),
        Obligation::mana(ManaCost::default()),
        Obligation::PayLife(1.into()),
        Obligation::mana(ManaCost::parse("U")),
    ];
    assert!(search.visit(game.fork_unobserved(), &owed, None).is_none());
    for start in 0..3 {
        assert_cached_failure(&mut search, &game, &owed[start..], None);
    }
    let mut paid = game.fork_unobserved();
    paid.change_life(PLAYER, -1).unwrap();
    assert_cached_failure(&mut search, &paid, &owed[3..], None);
}

#[test]
fn non_delve_coupled_plan_respects_forage_graveyard_reservations() {
    let (mut game, source, _) = board();
    let card = game.state.zones.zone_objects(ZoneType::Hand, PLAYER)[0];
    let graveyard_card = game.move_object(card, ZoneType::Graveyard);
    let mut payment = announced(&game, source, CostStage::ManaAbilities);
    payment
        .receipt
        .contribute(graveyard_card, How::Exiled, Toward::Forage);
    game.pending_choice = Some(PendingChoice::Pay {
        player: PLAYER,
        payment: Box::new(payment),
    });
    let need = GraveyardExile::count(CardPredicate::default(), 1, None, None);
    let root = PaymentModel::for_cost(
        &game,
        PLAYER,
        None,
        HelpSource::Fixed(Help::default()),
        game.current_hand_mana(PLAYER),
        Some(need),
        None,
        false,
    );
    assert!(root.coupled.is_some());
    // Only one card is in the graveyard and it is already reserved for forage,
    // so the printed graveyard-exile cost cannot be met without another arrival.
    assert!(root.problem(&Mana::default(), &[]).witness().is_none());
}
