use super::*;
use crate::flow::mana::tests::{life_budget, source, tapping_ability};

#[test]
fn floating_progress_matches_colored_hybrid_and_generic_pips() {
    let owe = |cost, pool| unfunded(&ManaCost::parse(cost), &Mana::parse(pool));
    assert_eq!(owe("1R", "R"), ManaCost::parse("1"));
    assert_eq!(owe("1RC", "RR"), ManaCost::parse("C"));
    // U can pay either hybrid, R only one. Matching must find the
    // reassignment regardless of the order in which the symbols occur.
    for cost in ["1{U/R}{U/G}", "1{U/G}{U/R}"] {
        assert_eq!(owe(cost, "UR"), ManaCost::parse("1"));
    }
    assert_eq!(owe("1{W/U}{R/G}{B/C}", "RR"), ManaCost::parse("{W/U}{B/C}"));
    let mut pool = Mana::parse("R");
    pool.add(&Mana::of_class(
        ManaRestriction::only(["Lesson"], []).into(),
        [0, 1, 0, 0, 0, 0],
    ));
    let before = pool.clone();
    assert_eq!(
        unfunded(&ManaCost::parse("1R"), &pool),
        ManaCost::parse("1")
    );
    assert_eq!(pool, before);
}

fn cost(text: &str) -> Obligation {
    Obligation::mana(ManaCost::parse(text))
}

#[test]
fn two_phyrexian_colors_share_one_life_budget() {
    let costs = [cost("{U/P}{R/P}")];
    let index = SupplyIndex::all(&[]);
    let payable = |life, pool| {
        let demand = Demand::new(life_budget(life), &costs, SourcePolicy::All, 0).unwrap();
        index.payable(&Mana::parse(pool), &demand, [None; 3], None)
    };
    assert_eq!(payable(2, ""), Some(false));
    assert_eq!(payable(2, "R"), Some(true));
    assert_eq!(payable(4, ""), Some(true));
}

#[test]
fn counted_mana_rejects_colored_shortfalls_without_claiming_a_witness() {
    let mut ability = tapping_ability(vec![Mana::parse("U"), Mana::parse("R")]);
    ability.tap_source = false;
    ability.chosen = Some(ChosenObjects {
        how: How::Tapped,
        remaining: 2,
        candidates: (0..4).map(PermanentId).collect::<Vec<_>>().into(),
    });
    let mut sources = (0..4).map(|i| source(i, None, vec![])).collect::<Vec<_>>();
    // Both abilities draw from the same four creatures, even if their own
    // permanents are tapped. One of the four candidates starts tapped too.
    for i in 4..6 {
        sources.push(source(i, None, vec![ability.clone()]));
        sources[i].untapped = false;
    }
    sources[0].untapped = false;
    sources.push(source(6, Some("G"), vec![]));
    let payable = |sources: &[ManaSource], price, pool| {
        let costs = [cost(price)];
        let demand = Demand::new(life_budget(20), &costs, SourcePolicy::All, 0).unwrap();
        SupplyIndex::all(sources).payable(&Mana::parse(pool), &demand, [None; 3], None)
    };

    assert_eq!(payable(&sources, "UR", ""), Some(false));
    assert_eq!(payable(&sources, "UU", ""), Some(false));
    assert_eq!(payable(&sources, "B", ""), Some(false));
    assert_eq!(payable(&sources, "UR", "U"), None);
    assert_eq!(payable(&sources, "UR", "UR"), Some(true));

    sources[0].untapped = true;
    assert_eq!(payable(&sources, "UR", ""), None);
    assert_eq!(payable(&sources, "UU", ""), None);

    // A source not covered by the bound still requires exact search.
    ability.chosen = None;
    ability.source_departure = Some(How::Sacrificed);
    ability.outputs = vec![Mana::parse("B")].into();
    sources[4].abilities.push(ability);
    assert_eq!(payable(&sources, "B", ""), None);
}

/// On tiny independent boards, try every tap by identity, and actually add
/// its chosen output or reduce the cost it helps. Then enumerate the remaining
/// spends through Mana, without supply classes or the search's bounds.
fn exhaustive(
    sources: &[ManaSource],
    excluded: Option<PermanentId>,
    pool: &Mana,
    costs: &[Obligation],
    graveyard: u32,
) -> bool {
    fn spend(pool: &Mana, costs: &[Obligation]) -> bool {
        let cost = match costs.split_first() {
            None => return true,
            Some((Obligation::Pay { cost, .. }, tail)) if cost.mana_value == 0 => {
                return spend(pool, tail);
            }
            Some((Obligation::Pay { cost, .. }, _)) => cost,
            Some((Obligation::Output { choices, .. }, tail)) => {
                return choices.iter().any(|output| {
                    let mut pool = pool.clone();
                    pool.add(output);
                    spend(&pool, tail)
                });
            }
            _ => unreachable!(),
        };
        let mut rest = costs.to_vec();
        pool.spending_choices(cost).into_iter().any(|choice| {
            let mut pool = pool.clone();
            pool.spend(&choice.unit);
            rest[0] = Obligation::mana(choice.remaining);
            spend(&pool, &rest)
        })
    }

    let Some((source, others)) = sources.split_first() else {
        return spend(pool, costs);
    };
    if exhaustive(others, excluded, pool, costs, graveyard) {
        return true;
    }
    if !source.untapped || excluded == Some(source.permanent) {
        return false;
    }
    let outputs =
        source
            .fixed
            .iter()
            .map(|output| (output, 0))
            .chain(source.abilities.iter().flat_map(|tap| {
                tap.outputs
                    .iter()
                    .map(move |output| (output, tap.graveyard_exile))
            }));
    for (output, exile) in outputs {
        let Some(remaining) = graveyard.checked_sub(exile) else {
            continue;
        };
        let mut pool = pool.clone();
        pool.add(output);
        if exhaustive(others, excluded, &pool, costs, remaining) {
            return true;
        }
    }
    let mut remaining = costs.to_vec();
    for (i, obligation) in costs.iter().enumerate() {
        let Obligation::Pay { cost, taps } = obligation else {
            continue;
        };
        for color in Color::COLORS
            .into_iter()
            .filter(|color| {
                *taps == Taps::Convoke
                    && cost.cost[*color as usize] != 0
                    && source.convoke_colors.contains(*color as usize)
            })
            .chain(
                (cost.generic() > 0
                    && ((*taps == Taps::Keyword && source.keyword)
                        || (*taps == Taps::Any && source.waterbend)))
                    .then_some(Color::Generic),
            )
        {
            remaining[i] = Obligation::Pay {
                cost: cost.less_pip(color),
                taps: *taps,
            };
            if exhaustive(others, excluded, pool, &remaining, graveyard) {
                return true;
            }
        }
        remaining[i] = obligation.clone();
    }
    false
}

#[test]
fn indexed_payment_matches_exhaustive_taps_and_spends() {
    let ally = ManaRestriction::only([], ["Ally"]);
    let blue = Mana::restricted_to(ally, [0, 1, 0, 0, 0, 0]);
    let mut restricted = source(0, None, vec![]);
    restricted.fixed = Some(blue.clone());
    restricted.keyword = true;
    let mut modal = source(
        1,
        None,
        vec![tapping_ability(vec![Mana::parse("U"), Mana::parse("R")])],
    );
    modal.convoke_colors = ManaTypeSet::of(Color::Green);
    modal.waterbend = true;
    let mut red = source(2, Some("R"), vec![]);
    red.waterbend = true;
    let colorless = source(3, Some("C"), vec![]);
    let all = [restricted, modal, red, colorless];
    let ally_blue = Obligation::mana(ManaCost {
        purpose: SpendingContext::ability(["Ally"]),
        ..ManaCost::parse("U")
    });
    let helped = vec![
        Obligation::Pay {
            cost: ManaCost::parse("G"),
            taps: Taps::Convoke,
        },
        Obligation::Pay {
            cost: ManaCost::parse("1"),
            taps: Taps::Keyword,
        },
        Obligation::Pay {
            cost: ManaCost::parse("1"),
            taps: Taps::Any,
        },
    ];
    let cases = [
        vec![cost(""), cost("UR")],
        vec![cost("UU")],
        vec![cost("UUR")],
        vec![cost("{U/R}{U/G}")],
        vec![cost("CC")],
        vec![cost("{1}{U/R}{U/G}")],
        vec![ally_blue.clone(), cost("{1}{U/R}")],
        vec![cost("U"), ally_blue],
        helped,
    ];
    for mask in 0..(1 << all.len()) {
        let mut board: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, source)| source.clone())
            .collect();
        for reverse in [false, true] {
            if reverse {
                board.reverse();
            }
            let index = SupplyIndex::all(&board);
            for pool in [Mana::default(), Mana::parse("U"), blue.clone()] {
                for costs in &cases {
                    let demand = Demand::new(life_budget(20), costs, SourcePolicy::All, 0).unwrap();
                    for excluded in [None, Some(PermanentId(1))] {
                        assert_eq!(
                            index.payable(&pool, &demand, [excluded, None, None], None),
                            Some(exhaustive(&board, excluded, &pool, costs, 0)),
                            "board {mask:b}, reversed {reverse}, {pool:?}, {costs:?}, excluded {excluded:?}"
                        );
                    }
                    if let [Obligation::Pay {
                        cost,
                        taps: Taps::None,
                    }] = costs.as_slice()
                    {
                        let plan = index.plan(&board, &pool, &demand).unwrap();
                        assert_eq!(plan.is_some(), exhaustive(&board, None, &pool, costs, 0));
                        if let Some(plan) = plan {
                            assert!(produce_from_plan(&board, &pool, &plan, 0).can_pay(cost));
                        }
                    }
                }
            }
        }
    }
}

fn produce_from_plan(
    sources: &[ManaSource],
    pool: &Mana,
    plan: &[PaymentStep],
    mut graveyard: u32,
) -> Mana {
    let mut used = FastHashSet::default();
    let mut pool = pool.clone();
    let mut steps = plan.iter();
    loop {
        let (id, activation) = match steps.next().unwrap() {
            PaymentStep::Fixed(id) => (*id, None),
            PaymentStep::Activate(id, activation) => (*id, Some(*activation)),
            PaymentStep::Spend => break,
            step => panic!("unexpected {step:?}"),
        };
        assert!(used.insert(id), "tap used twice");
        let source = sources
            .iter()
            .find(|source| source.permanent == id)
            .unwrap();
        assert!(source.untapped);
        let output = if let Some(activation) = activation {
            let (Some(PaymentStep::Spend), Some(PaymentStep::Output(mode))) =
                (steps.next(), steps.next())
            else {
                panic!("expected a paid zero-fee activation and output mode");
            };
            let ability = source
                .abilities
                .iter()
                .find(|ability| ability.kind == ManaActivationKind::Activated(activation))
                .unwrap();
            graveyard = graveyard
                .checked_sub(ability.graveyard_exile)
                .expect("graveyard overspent");
            &ability.outputs[*mode]
        } else {
            source.fixed.as_ref().unwrap()
        };
        pool.add(output);
    }
    assert!(steps.next().is_none());
    pool
}

#[test]
fn indexed_plan_reroutes_a_floating_unit_and_expands_distinct_class_members() {
    let mut blue = source(0, Some("U"), vec![]);
    let red = Mana::parse("R");
    let cost = ManaCost::parse("{R/G}{U/R}");
    let owed = [Obligation::mana(cost.clone())];
    let demand = Demand::new(life_budget(20), &owed, SourcePolicy::All, 0).unwrap();
    let index = SupplyIndex::all(std::slice::from_ref(&blue));
    let plan = index
        .plan(std::slice::from_ref(&blue), &red, &demand)
        .unwrap()
        .unwrap();
    assert_eq!(
        plan,
        [PaymentStep::Fixed(blue.permanent), PaymentStep::Spend]
    );
    assert!(produce_from_plan(&[blue.clone()], &red, &plan, 0).can_pay(&cost));

    blue.untapped = false;
    let modal = |id, activation| {
        let mut ability = tapping_ability(vec![Mana::parse("U"), Mana::parse("R")]);
        ability.kind = ManaActivationKind::Activated(activation);
        source(id, None, vec![ability])
    };
    // Equal supply classes need not have the same native ability index.
    let board = [blue, modal(1, 2), modal(2, 4)];
    let empty = Mana::default();
    let plan = SupplyIndex::all(&board)
        .plan(&board, &empty, &demand)
        .unwrap()
        .unwrap();
    assert!(matches!(
        &plan[..],
        [
            PaymentStep::Activate(PermanentId(1), 2),
            PaymentStep::Spend,
            PaymentStep::Output(_),
            PaymentStep::Activate(PermanentId(2), 4),
            PaymentStep::Spend,
            PaymentStep::Output(_),
            PaymentStep::Spend
        ]
    ));
    assert!(produce_from_plan(&board, &empty, &plan, 0).can_pay(&cost));
}

#[test]
fn indexed_payment_does_not_split_a_bundle_or_dismiss_a_filter() {
    let bundle = source(0, Some("UR"), vec![]);
    let mut filter = tapping_ability(vec![Mana::parse("R")]);
    filter.cost = ManaCost::parse("U");
    let filter = source(1, None, vec![filter]);
    let island = source(2, Some("U"), vec![]);
    let index = SupplyIndex::all(&[bundle, filter, island]);
    let blue = [cost("U")];
    let both = [cost("UR")];
    assert_eq!(
        index.payable(
            &Mana::default(),
            &Demand::new(life_budget(20), &blue, SourcePolicy::All, 0).unwrap(),
            [None; 3],
            None,
        ),
        Some(true)
    );
    assert_eq!(
        index.payable(
            &Mana::default(),
            &Demand::new(life_budget(20), &both, SourcePolicy::All, 0).unwrap(),
            [None; 3],
            None,
        ),
        None
    );
}

#[test]
fn indexed_dominance_requires_the_same_tap_color_and_spending_permission() {
    let restricted = Mana::restricted_to(ManaRestriction::only([], ["Ally"]), [0, 1, 0, 0, 0, 0]);
    let filter = |output| {
        let mut tap = tapping_ability(vec![output]);
        tap.cost = ManaCost::parse("1");
        tap
    };
    let mut blue = source(0, Some("U"), vec![filter(restricted.clone())]);
    let costs = [cost("R")];
    let demand = Demand::new(life_budget(20), &costs, SourcePolicy::All, 0).unwrap();
    let spare = source(1, Some("U"), vec![]);
    let payable = |blue: &ManaSource, excluded| {
        SupplyIndex::all(&[blue.clone(), spare.clone()]).payable(
            &Mana::default(),
            &demand,
            [excluded, None, None],
            None,
        )
    };
    // The free blue may pay anything that the paid, restricted blue could.
    assert_eq!(payable(&blue, None), Some(false));
    blue.fixed = Some(restricted);
    // An equal restriction is sufficient too.
    assert_eq!(payable(&blue, None), Some(false));
    blue.abilities = vec![filter(Mana::parse("U"))];
    // The only unrestricted blue on this permanent costs mana. Spares on
    // other permanents can fund the fee, but cannot dominate this filter.
    assert_eq!(payable(&blue, None), None);
    assert_eq!(payable(&blue, Some(blue.permanent)), Some(false));
    blue.abilities[0].tap_source = false;
    assert_eq!(payable(&blue, Some(blue.permanent)), None);
}

#[test]
fn indexed_pinned_filter_matches_exhaustive_fee_then_caller_spends() {
    let restricted = Mana::restricted_to(ManaRestriction::only([], ["Ally"]), [0, 1, 0, 0, 0, 0]);
    let red = Mana::parse("R");
    let blue = Mana::parse("U");
    let mut filter = tapping_ability(vec![red.clone(), blue.clone()]);
    filter.cost = ManaCost {
        purpose: SpendingContext::ability(["Ally"]),
        ..ManaCost::parse("U")
    };
    // The pinned permanent's free blue can't fund its filter either.
    let mut pinned = source(0, Some("U"), vec![filter.clone()]);
    pinned.waterbend = true;
    let mut island = source(1, None, vec![]);
    island.fixed = Some(restricted.clone());
    let mountain = source(2, Some("R"), vec![]);
    let tap_only = source(3, None, vec![]);
    let mut helper = tap_only.clone();
    helper.waterbend = true;
    let helped = Obligation::Pay {
        cost: ManaCost::parse("1"),
        taps: Taps::Any,
    };
    for fuel in [vec![], vec![island.clone()], vec![island, mountain]] {
        for helper in [tap_only.clone(), helper.clone()] {
            let board = [vec![pinned.clone(), helper], fuel.clone()].concat();
            let index = SupplyIndex::all(&board);
            for pool in [&Mana::default(), &blue, &restricted] {
                for tail in [
                    vec![],
                    vec![cost("U")],
                    vec![cost("RR")],
                    vec![cost("R"), helped.clone()],
                ] {
                    let mut concrete = filter.obligations();
                    concrete.extend(tail.clone());
                    assert_eq!(
                        index.payable(
                            pool,
                            &Demand::new(life_budget(20), &concrete, SourcePolicy::All, 0).unwrap(),
                            [Some(pinned.permanent), None, None],
                            None,
                        ),
                        Some(exhaustive(&board[1..], None, pool, &concrete, 0)),
                        "board {board:?}, pool {pool:?}, caller {tail:?}",
                    );
                }
            }
        }
    }
}

#[test]
fn indexed_counted_taps_split_a_supply_class_by_eligibility() {
    let index = SupplyIndex::all(&[
        source(0, Some("R"), vec![]),
        source(1, Some("R"), vec![]),
        source(2, None, vec![]),
    ]);
    let [dual_use, mana_only, tap_only] = [0, 1, 2].map(PermanentId);
    let costs = [cost("R")];
    let demand = Demand::new(life_budget(20), &costs, SourcePolicy::All, 0).unwrap();
    let payable = |selected, excluded, pool| {
        index.payable(
            &Mana::parse(pool),
            &demand,
            [excluded, None, None],
            Some(CountedTaps {
                candidates: &[dual_use, tap_only],
                count: 2,
                selected,
            }),
        )
    };
    assert_eq!(payable(None, None, ""), Some(true));
    assert_eq!(payable(Some(dual_use), None, ""), Some(true));
    assert_eq!(payable(Some(mana_only), None, ""), Some(false));
    assert_eq!(payable(None, Some(mana_only), ""), Some(false));
    assert_eq!(payable(None, Some(mana_only), "R"), Some(true));
    assert_eq!(payable(Some(dual_use), Some(dual_use), "R"), Some(false));
    assert_eq!(payable(None, Some(tap_only), "R"), Some(false));
}

fn exile_tap(id: usize, fixed: Option<&str>, outputs: Vec<Mana>) -> ManaSource {
    let mut tap = tapping_ability(outputs);
    tap.graveyard_exile = 1;
    source(id, fixed, vec![tap])
}

#[test]
fn graveyard_taps_match_exhaustive_spends_and_realize_their_modes() {
    let tender = || ["W", "U", "B", "R", "G"].map(Mana::parse).to_vec();
    let restricted = Mana::restricted_to(ManaRestriction::only([], ["Ally"]), [0, 1, 0, 0, 0, 0]);
    let cases = [
        ManaCost::parse("G"),
        ManaCost::parse("UG"),
        ManaCost::parse("UU"),
        ManaCost::parse("1UG"),
        ManaCost::parse("{U/G}{R}"),
        ManaCost {
            purpose: SpendingContext::ability(["Ally"]),
            ..ManaCost::parse("UU")
        },
    ];
    // Several disjoint profiles, then a free alternative sharing a tap
    // with the same exile profile as the other permanents.
    for all in [
        [
            exile_tap(0, None, tender()),
            exile_tap(1, None, vec![Mana::parse("G")]),
            exile_tap(2, None, vec![restricted]),
            source(3, Some("R"), vec![]),
        ],
        [
            exile_tap(0, None, tender()),
            exile_tap(1, Some("G"), tender()),
            exile_tap(2, Some("R"), tender()),
            exile_tap(3, None, tender()),
        ],
    ] {
        for mask in 0..16 {
            let board: Vec<_> = all
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, s)| s.clone())
                .collect();
            let index = SupplyIndex::all(&board);
            let pool = Mana::default();
            for cost in &cases {
                let costs = [Obligation::mana(cost.clone())];
                for graveyard in 0..=4 {
                    let budget = CostBudget {
                        graveyard,
                        ..life_budget(20)
                    };
                    let demand = Demand::new(budget, &costs, SourcePolicy::All, 0).unwrap();
                    let expected = exhaustive(&board, None, &pool, &costs, graveyard);
                    assert_eq!(
                        index.payable(&pool, &demand, [None; 3], None),
                        Some(expected)
                    );
                    let plan = index.plan(&board, &pool, &demand).unwrap();
                    assert_eq!(plan.is_some(), expected);
                    if let Some(path) = plan {
                        assert!(produce_from_plan(&board, &pool, &path, graveyard).can_pay(cost));
                    }
                    let pinned = [Obligation::Exile(1), costs[0].clone()];
                    let demand = Demand::new(budget, &pinned, SourcePolicy::All, 0).unwrap();
                    let id = Some(PermanentId(0));
                    let expected =
                        graveyard > 0 && exhaustive(&board, id, &pool, &costs, graveyard - 1);
                    assert_eq!(
                        index.payable(&pool, &demand, [id, None, None], None),
                        Some(expected)
                    );
                }
            }
        }
    }
}

#[test]
fn graveyard_taps_share_convoke_and_counted_capacity() {
    let mut tender = exile_tap(0, None, vec![Mana::parse("U"), Mana::parse("G")]);
    tender.convoke_colors = ManaTypeSet::of(Color::Green);
    let other = exile_tap(1, None, vec![Mana::parse("U"), Mana::parse("G")]);
    let board = [tender, other];
    let index = SupplyIndex::all(&board);
    let pool = Mana::default();
    let budget = CostBudget {
        graveyard: 1,
        ..life_budget(20)
    };
    let costs = [Obligation::Pay {
        cost: ManaCost::parse("UG"),
        taps: Taps::Convoke,
    }];
    let demand = Demand::new(budget, &costs, SourcePolicy::All, 0).unwrap();
    assert_eq!(index.payable(&pool, &demand, [None; 3], None), Some(true));
    assert_eq!(
        index.payable(&pool, &demand, [Some(PermanentId(1)), None, None], None),
        Some(false)
    );
    let counted = CountedTaps {
        candidates: &[PermanentId(0)],
        count: 1,
        selected: None,
    };
    assert_eq!(
        index.payable(&pool, &demand, [None; 3], Some(counted)),
        Some(false)
    );
    let one = [cost("U")];
    let one = Demand::new(budget, &one, SourcePolicy::All, 0).unwrap();
    assert_eq!(
        index.payable(&pool, &one, [None; 3], Some(counted)),
        Some(true)
    );
    let asymmetric = [board[0].clone(), exile_tap(1, None, vec![Mana::parse("G")])];
    assert_eq!(
        SupplyIndex::all(&asymmetric).payable(&pool, &demand, [None; 3], None),
        None
    );
}

#[test]
fn pinned_graveyard_output_cannot_spend_the_same_card_again() {
    let mut model = PaymentModel {
        scan: None,
        coupled: None,
        life_colors: 0,
        cache: None,
        sources: Arc::new(
            (0..2)
                .map(|id| exile_tap(id, None, vec![Mana::parse("U"), Mana::parse("G")]))
                .collect(),
        ),
        life: life_budget(20),
    };
    let pool = Mana::default();
    let costs = [cost("UG")];
    for cards in 0..=2 {
        model.life.graveyard = cards;
        for id in 0..2 {
            assert_eq!(
                model.problem(&pool, &costs).activation_is_legal(id, 0),
                cards == 2
            );
        }
    }
}

#[test]
fn cant_spend_mana_requires_both_convoke_and_delve() {
    let mut cost = ManaCost::parse("{B/G}{B/G}");
    cost.purpose = SpendingContext::cast(["Avatar"], []);
    let SpendingContext::Cast { no_mana, .. } = &mut cost.purpose else {
        unreachable!()
    };
    *no_mana = true;
    let costs = [
        Obligation::Exile(5),
        Obligation::Pay {
            cost,
            taps: Taps::Convoke,
        },
    ];
    let mut board = [source(0, Some("G"), vec![]), source(1, None, vec![])];
    board[0].convoke_colors = ManaTypeSet::of(Color::Green);
    board[1].convoke_colors = ManaTypeSet::of(Color::Black);
    let index = SupplyIndex::all(&board);
    let mut pool = Mana::parse("GGGGGGG");
    pool.add(&Mana::restricted_to(
        ManaRestriction::spell(["Avatar"]),
        [0, 0, 2, 0, 0, 0],
    ));
    for (graveyard, excluded, expected) in [
        (5, None, true),
        (4, None, false),
        (5, Some(PermanentId(1)), false),
    ] {
        let budget = CostBudget {
            graveyard,
            ..life_budget(20)
        };
        let demand = Demand::new(budget, &costs, SourcePolicy::All, 0).unwrap();
        assert_eq!(
            index.payable(&pool, &demand, [excluded, None, None], None),
            Some(expected)
        );
    }
}

fn life_tap(delta: i32) -> ManaActivation {
    let mut tap = tapping_ability(vec![Mana::parse("G")]);
    tap.facts.life = true;
    tap.life_delta = delta;
    tap
}

#[test]
fn life_suffix_modes_share_taps_and_preserve_painless_assignments() {
    let pool = Mana::default();
    for delta in [-1, 0, 1] {
        let mut mixed = exile_tap(0, Some("C"), vec![Mana::parse("U")]);
        let mut life = life_tap(delta);
        life.kind = ManaActivationKind::Activated(1);
        mixed.abilities.push(life);
        let board = [
            mixed,
            exile_tap(1, None, vec![Mana::parse("U")]),
            source(2, Some("C"), vec![life_tap(delta)]),
            source(3, Some("G"), vec![]),
        ];
        let mut painless = board.clone();
        for source in &mut painless {
            source.abilities.retain(|a| !a.facts.life);
        }
        let index = SupplyIndex::all(&board);
        for graveyard in 0..=2 {
            let budget = CostBudget {
                graveyard,
                ..life_budget(0)
            };
            for price in ["G", "1G", "GG", "1GG", "GGG", "UGG", "UUGG", "UUGGG", "CGG"] {
                let mana = ManaCost::parse(price);
                let costs = [cost(price)];
                let demand = Demand::new(budget, &costs, SourcePolicy::All, 0).unwrap();
                for excluded in [None, Some(PermanentId(0)), Some(PermanentId(3))] {
                    assert_eq!(
                        index.payable(&pool, &demand, [excluded, None, None], None),
                        Some(exhaustive(&board, excluded, &pool, &costs, graveyard)),
                        "{price}, graveyard {graveyard}, excluded {excluded:?}"
                    );
                }
                let plan = index.plan(&board, &pool, &demand).unwrap();
                assert_eq!(
                    plan.is_some(),
                    exhaustive(&board, None, &pool, &costs, graveyard)
                );
                if let Some(path) = plan {
                    let produced = produce_from_plan(&board, &pool, &path, graveyard);
                    assert!(produced.can_pay(&mana));
                    assert_eq!(produced.total(), u16::from(mana.mana_value));
                    let life_modes = path
                        .iter()
                        .filter(|step| {
                            matches!(
                                step,
                                PaymentStep::Activate(PermanentId(0), 1)
                                    | PaymentStep::Activate(PermanentId(2), 0)
                            )
                        })
                        .count();
                    // The basic supplies one green. Neither C mode needs to hurt for generic.
                    assert_eq!(life_modes, price.matches('G').count() - 1, "{price}");
                    assert_eq!(
                        life_modes == 0,
                        exhaustive(&painless, None, &pool, &costs, graveyard)
                    );
                }
            }
        }
    }
}

#[test]
fn life_suffix_payments_respect_life_after_the_pinned_tap() {
    let pool = Mana::default();
    for delta in [-1, 0, 1] {
        let board = vec![source(0, Some("C"), vec![life_tap(delta)])];
        let index = SupplyIndex::all(&board);
        for life in 0..=2 {
            let mut model = PaymentModel {
                scan: None,
                coupled: None,
                life_colors: 0,
                cache: None,
                sources: Arc::new(board.clone()),
                life: life_budget(life),
            };
            for (costs, colors) in [
                (vec![cost("G"), Obligation::PayLife(2.into())], 0),
                (vec![cost("G{B/P}")], 0),
                (vec![cost("GB")], Color::Black.bit()),
            ] {
                model.life_colors = colors;
                let demand = Demand::new(model.life, &costs, SourcePolicy::All, colors).unwrap();
                assert_eq!(index.payable(&pool, &demand, [None; 3], None), None);
                assert_eq!(index.plan(&board, &pool, &demand), None);
                // Only the green mode can fund G. The other pip or explicit
                // life payment then needs two life, including any gain.
                let problem = model.problem(&pool, &costs);
                assert_eq!(
                    problem.is_feasible(),
                    life + delta >= 2,
                    "{costs:?}, {life}, {delta}"
                );
                assert_eq!(problem.activation_is_legal(0, 0), life + delta >= 2);
            }
        }
    }
}

#[test]
fn life_suffix_does_not_dominate_a_painless_filter() {
    let mut filter = tapping_ability(vec![Mana::parse("G")]);
    filter.cost = ManaCost::parse("1");
    filter.kind = ManaActivationKind::Activated(1);
    let costs = [cost("R")];
    let demand = Demand::new(life_budget(20), &costs, SourcePolicy::All, 0).unwrap();
    for delta in [-1, 0, 1] {
        let board = [source(0, None, vec![life_tap(delta), filter.clone()])];
        assert_eq!(
            SupplyIndex::all(&board).payable(&Mana::parse("C"), &demand, [None; 3], None),
            None
        );
    }
}

#[test]
fn registered_single_unit_life_suffix_taps_have_indexed_witnesses() {
    use crate::flow::mana::tests::registered_mana_suffixes;
    use crate::state::player::PlayerConfig;

    let player = PlayerId(0);
    let mut checked = Vec::new();
    for name in registered_mana_suffixes() {
        let mut game = Game::new(
            vec![
                PlayerConfig::new("payer", [(name.clone(), 40)].into()),
                PlayerConfig::new("opponent", [("Forest".into(), 40)].into()),
            ],
            710,
            false,
        );
        game.keep_opening_hands();
        let id = game
            .scenario_force_battlefield(player, &name, true)
            .unwrap();
        let model = PaymentModel::current(&game, player, None);
        for source in model.sources.iter().filter(|s| s.permanent == id) {
            for tap in &source.abilities {
                if !tap.tap_source
                    || !tap.facts.life
                    || tap.facts.unverified_suffix
                    || tap.life_cost != 0
                    || tap.cost.mana_value != 0
                    || tap.graveyard_exile != 0
                    || tap.outputs.iter().any(|out| out.total() != 1)
                {
                    continue;
                }
                assert!(model.coupled.is_none(), "{name}");
                let board = std::slice::from_ref(source);
                let index = SupplyIndex::all(board);
                let pool = Mana::default();
                for output in tap.outputs.iter() {
                    let unit = Unit::from_output(output).unwrap();
                    let price = ManaCost::parse(Color::MANA_TYPES[unit.color].symbol());
                    let costs = [Obligation::mana(price.clone())];
                    let demand = Demand::new(model.life, &costs, SourcePolicy::All, 0).unwrap();
                    assert_eq!(
                        index.payable(&pool, &demand, [None; 3], None),
                        Some(true),
                        "{name}"
                    );
                    let path = index
                        .plan(board, &pool, &demand)
                        .flatten()
                        .unwrap_or_else(|| panic!("{name} {price:?}"));
                    assert!(
                        produce_from_plan(board, &pool, &path, 0).can_pay(&price),
                        "{name}"
                    );
                }
                checked.push(name.clone());
            }
        }
    }
    assert!(checked.len() >= 16, "{checked:?}");
}
