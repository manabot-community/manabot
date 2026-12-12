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
        effects: vec![Effect::add_mana(Mana::parse("G"))],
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
    }));
    ability
}

fn model(game: &Game, tapped_return: Option<TappedReturn>) -> PaymentModel<'_> {
    // Force the coupled path independently of the fixture's mana arithmetic.
    game.payment_model_with_help(
        PLAYER,
        None,
        Help::default(),
        Some(GraveyardExile {
            predicate: Box::default(),
            count: 0,
            source: None,
            excluded: None,
        }),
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
        failed: FastHashSet::default(),
    }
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
        frame: EffectFrame::new(PLAYER, Vec::new()),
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
        sacrifice_remaining: 0,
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
            effects: vec![Effect::add_mana(Mana::parse("G"))],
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
        let search = search(coupled);
        let mut fork = game.fork_unobserved();
        assert_eq!(
            available(&search.reserved_model(&fork, &[]).0, source),
            Some(1)
        );
        finish_upfront(&mut fork);
        assert_eq!(
            available(&search.reserved_model(&fork, &[]).0, source),
            Some(1)
        );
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
    let search = search(coupled);
    let mut fork = game.fork_unobserved();
    assert!(coupled.tapped_return.is_none());
    assert!(coupled.tapped_return_holds(&fork, |_| true));
    assert_eq!(
        available(&search.reserved_model(&fork, &[]).0, source),
        None
    );
    *fork.state.suspended_decision_mut() = None;
    assert_eq!(
        available(&search.reserved_model(&fork, &[]).0, source),
        None
    );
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
    let search = search(coupled);
    let mut fork = game.fork_unobserved();
    assert_eq!(
        available(&search.reserved_model(&fork, &[]).0, source),
        Some(1)
    );
    finish_upfront(&mut fork);
    assert!(fork.state.permanent_of(sacrifice).is_none());
    assert_eq!(
        available(&search.reserved_model(&fork, &[]).0, source),
        Some(1)
    );
}

#[test]
fn tapped_return_cannot_use_the_upfront_sacrifice() {
    let (mut game, source, creature) = board();
    game.tap_permanent(creature, true);
    let sacrifice = game.permanent_object(creature).unwrap();
    let mut activation = ManaUpfrontActivation::new(ManaCost::default(), &sacrificing_ability());
    activation
        .chosen
        .contribute(sacrifice, How::Sacrificed, Toward::Printed);
    suspend(&mut game, upfront(source, activation, None));
    let predicate = CardPredicate {
        tapped: true,
        ..CardPredicate::card_type(CardType::Creature)
    };
    let need = TappedReturn {
        source: None,
        cost: Box::new(SacrificeCost {
            count: 1,
            predicate,
            another: false,
            attached_to_source: false,
        }),
    };
    let root = model(&game, Some(need));
    let coupled = root.coupled.as_deref().unwrap();
    let mut fork = game.fork_unobserved();
    assert!(!coupled.tapped_return_holds(&fork, |_| true));
    assert!(!coupled.payable(Mana::default(), vec![], SourcePolicy::All));
    finish_upfront(&mut fork);
    assert!(!coupled.tapped_return_holds(&fork, |_| true));
    let completed = model(&fork, coupled.tapped_return.clone());
    assert!(!completed.coupled.as_deref().unwrap().payable(
        fork.pooled_mana(PLAYER),
        vec![],
        SourcePolicy::All,
    ));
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
            assert_eq!(
                game.mana_abilities_closed(PLAYER),
                closed,
                "{caller}, {player:?}"
            );
            let expected = (!closed).then_some(2);
            let root = model(&game, None);
            assert_eq!(available(&root, source), expected, "{caller}, {player:?}");
            let fork = game.fork_unobserved();
            let (fork_model, _) =
                search(root.coupled.as_deref().unwrap()).reserved_model(&fork, &[]);
            assert_eq!(
                available(&fork_model, source),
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
        payment.owed.push(CostComponent::ReturnToHand(
            SacrificeCost {
                count: 1,
                predicate: CardPredicate {
                    tapped: true,
                    ..CardPredicate::card_type(CardType::Creature)
                },
                another: false,
                attached_to_source: false,
            },
            Toward::Printed,
        ));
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
                game.tap_permanent(return_candidate, true);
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
