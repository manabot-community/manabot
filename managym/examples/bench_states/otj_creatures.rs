use super::{
    actions, advance_to, before_resolution, combat, follow, hob,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind as Kind, CounterKind, Env, PlayerId, Recipe, Seat,
    State, StepKind, Target, ZoneType,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new(
        "otj-taii-wakeen",
        "Taii and Torbran boost Pyroclasm to exactly kill N Dragons",
    ),
    State::new(
        "otj-vraska-treasures",
        "Vraska buys N Lions killed by Pyroclasm",
    ),
    State::new(
        "otj-vial-smasher",
        "N Rogues return together under Vial Smasher",
    ),
    State::new(
        "otj-gitrog-saddlers",
        "Gitrog chooses among N saddlers and N lands",
    ),
    State::new(
        "otj-roxanne-tokens",
        "Roxanne pays for Gray Ogre with N Meteorites and Treasures",
    ),
    State::new(
        "otj-selvala-powers",
        "Selvala pays for Gray Ogre beside N creatures with mixed powers",
    ),
    State::new(
        "otj-prairie-counters",
        "N Prairie Dog activations and Doubling Season on N Entertainer recipients",
    ),
    State::new(
        "otj-possum-saddlers",
        "Rambling Possum can return any of N saddlers",
    ),
    State::new(
        "otj-brawler-batch",
        "Dread Summons creates N Zombies under Railway Brawler",
    ),
    State::new(
        "otj-kambal-batch",
        "Kambal copies N opposing Dread Summons Zombies, then drains once",
    ),
    State::new(
        "otj-jasper-exile",
        "N outlaws give Jasper N opposing spells payable with off-color mana",
    ),
    State::new(
        "otj-kellan-hand",
        "Kellan offers a free permanent among N cards after a cast from exile",
    ),
    State::new(
        "otj-lazav-graveyards",
        "Lazav commits a crime with N cards across both graveyards",
    ),
    State::new(
        "otj-ghired",
        "N Ogres copying N tokens that entered this turn",
    ),
    State::new(
        "otj-ertha",
        "N Mercenaries with a copied activation and new targets",
    ),
    State::new(
        "otj-geralf",
        "Dread Summons creates N Zombies together under Geralf",
    ),
    State::new(
        "otj-summons",
        "Dread Summons with a Gray Ogre instead of Geralf",
    ),
    State::new(
        "otj-static-hand",
        "N uncastable Archangels with static abilities and no plot",
    ),
    State::new("otj-fblthp", "Two library plot prices after N plots"),
    State::new("otj-eriette", "N Pacifisms stealing N opposing Bear Cubs"),
    State::new("otj-fortune", "Fortune attacks with N recorded saddlers"),
    State::new(
        "otj-beaver",
        "Giant Beaver attacks with N recorded saddlers",
    ),
    State::new(
        "otj-calamity",
        "N distinct saddlers, two attacking copies and delayed sacrifices",
    ),
    State::new(
        "otj-tithes",
        "N attackers facing two Archangels and six planeswalkers",
    ),
    State::new(
        "otj-block-tax",
        "Two Archangels and N menace attackers facing N blockers with mana for half",
    ),
    State::new(
        "otj-block-free",
        "Same menace board with two Wind Drakes replacing the Archangels",
    ),
    State::new(
        "otj-akul",
        "Akul sacrifices three of N creatures to put one of N creatures from hand into play",
    ),
    State::new(
        "otj-felidar",
        "Cactusfolk Sureshot and saddled Bounding Felidar with N Craw Wurms",
    ),
    State::new(
        "otj-breeches",
        "Breeches sacrifices one of N artifacts and copies Arc Trail with N opposing creatures",
    ),
    State::new("otj-jumper", "Claim Jumper searches twice among N Plains"),
    State::new(
        "otj-bonny",
        "Bonny Pall attacks beside Beau with N lands each in hand and graveyard",
    ),
];

const WALKERS: [&str; 6] = [
    "Ajani, Caller of the Pride",
    "Chandra, Flameshaper",
    "Liliana, Dreadhorde General",
    "Vivien Reid",
    "Kaito, Cunning Infiltrator",
    "Jace, Reality Sculptor",
];

pub(super) fn seats(name: &str, n: usize, [us, them]: &mut [Seat; 2]) {
    match name {
        "otj-taii-wakeen" => {
            us.add("Taii Wakeen, Perfect Shot", 1);
            us.add("Torbran, Thane of Red Fell", 1);
            us.hand.push("Pyroclasm".into());
            us.library_top = vec!["Forest".into(); n + 1];
            them.add("Shivan Dragon", n);
        }
        "otj-vraska-treasures" => {
            us.add("Vraska, the Silencer", 1);
            us.hand.push("Gray Ogre".into());
            us.hand.push("Pyroclasm".into());
            them.add("Savannah Lions", n);
        }
        "otj-vial-smasher" => {
            us.add("Vial Smasher, Gleeful Grenadier", 1);
            us.hand.push("Rise of the Dark Realms".into());
            us.graveyard = vec!["Ravine Raider".into(); n];
        }
        "otj-gitrog-saddlers" => {
            us.add("The Gitrog, Ravenous Ride", 1);
            us.add("Gray Ogre", n);
            us.hand = hob::distinct_cards(n, |card| card.types.is_land());
            us.library_top = vec!["Hill Giant".into(); n + 3];
        }
        "otj-roxanne-tokens" => {
            us.add("Roxanne, Starfall Savant", 1);
            us.cycle(&["token.meteorite", "token.treasure"], n);
            us.hand.push("Gray Ogre".into());
        }
        "otj-selvala-powers" => {
            us.add("Selvala, Eager Trailblazer", 1);
            us.cycle(
                &[
                    "Gray Ogre",
                    "Hill Giant",
                    "token.mercenary_1_1_r",
                    "Hill Giant",
                ],
                n,
            );
            us.hand.push("Gray Ogre".into());
        }
        "otj-prairie-counters" => {
            us.add("Prairie Dog", 1);
            us.add("Doubling Season", 1);
            us.add("Raucous Entertainer", 1);
            us.entered = vec!["Hill Giant".into(); n];
        }
        "otj-ghired" => {
            us.add("Ghired, Mirror of the Wilds", 1);
            us.add("Gray Ogre", n);
            us.tokens = vec!["token.zombie_2_2_b".into(); n];
        }
        "otj-ertha" => {
            us.add("Ertha Jo, Frontier Mentor", 1);
            us.tokens = vec!["token.mercenary_1_1_r".into(); n];
        }
        "otj-brawler-batch" | "otj-geralf" | "otj-summons" | "otj-kambal-batch" => {
            us.add(
                if name == "otj-brawler-batch" {
                    "Railway Brawler"
                } else if name == "otj-geralf" {
                    "Geralf, the Fleshwright"
                } else {
                    "Gray Ogre"
                },
                1,
            );
            if name == "otj-kambal-batch" {
                them.add("Kambal, Profiteering Mayor", 1);
            }
            us.hand.push("Dread Summons".into());
            us.library_top = vec!["Bear Cub".into(); n];
        }
        "otj-jasper-exile" => {
            us.add("Laughing Jasper Flint", 1);
            us.add("Mine Raider", n - 1);
            us.add("Island", 3);
            them.library_top = vec!["Bear Cub".into(); n];
            them.library_top.push("Plains".into());
        }
        "otj-kellan-hand" => {
            us.add("Kellan, the Kid", 1);
            // Identical hand cards collapse to a single free-cast choice.
            let eligible = n - n / 4;
            us.hand = hob::distinct_cards(eligible.saturating_sub(2), |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.mana_cost
                        .as_ref()
                        .is_some_and(|m| m.mana_value <= 4 && m.x == 0)
                    && c.statics.is_empty()
                    && c.name != "Loan Shark"
                    && c.abilities.is_empty()
            });
            us.hand.extend(
                ["Walking Ballista", "Bonecrusher Giant"]
                    .into_iter()
                    .take(eligible)
                    .map(String::from),
            );
            us.hand.resize(n, "Craw Wurm".into());
            us.hand.push("Loan Shark".into());
        }
        "otj-lazav-graveyards" => {
            us.add("Lazav, Familiar Stranger", 1);
            us.graveyard = hob::distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.inset.is_none()
                    && c.activated_abilities.is_empty()
                    && c.statics.is_empty()
            });
            them.graveyard = us.graveyard.split_off(n / 2);
        }
        "otj-static-hand" => us.hand = vec!["Archangel of Tithes".into(); n],
        "otj-fblthp" => {
            us.add("Fblthp, Lost on the Range", 1);
            us.library_top = vec!["Brimstone Roundup".into(); n + 1];
        }
        "otj-eriette" => {
            us.add("Eriette, the Beguiler", 1);
            us.hand = vec!["Pacifism".into(); n];
            them.add("Bear Cub", n);
        }
        "otj-possum-saddlers" | "otj-fortune" | "otj-beaver" => {
            us.add(
                if name == "otj-possum-saddlers" {
                    "Rambling Possum"
                } else if name == "otj-fortune" {
                    "Fortune, Loyal Steed"
                } else {
                    "Giant Beaver"
                },
                1,
            );
            us.add("Gray Ogre", n);
        }
        "otj-calamity" => {
            us.add("Calamity, Galloping Inferno", 1);
            us.add("Gray Ogre", n);
        }
        "otj-tithes" => {
            us.add("Gray Ogre", n);
            us.add("Forest", 4);
            them.add("Archangel of Tithes", 2);
            for walker in WALKERS {
                them.add(walker, 1);
            }
        }
        "otj-block-tax" | "otj-block-free" => {
            us.add(
                if name == "otj-block-tax" {
                    "Archangel of Tithes"
                } else {
                    "Wind Drake"
                },
                2,
            );
            us.add("Boggart Brute", n);
            them.add("Wind Drake", n);
            them.add("Plains", n.saturating_sub(1));
        }
        "otj-akul" => {
            us.add("Akul the Unrepentant", 1);
            us.add("Gray Ogre", n);
            us.hand = hob::vanilla_creatures(n);
        }
        "otj-felidar" => {
            us.add("Bounding Felidar", 1);
            us.add("Cactusfolk Sureshot", 1);
            us.add("Craw Wurm", n);
        }
        "otj-breeches" => {
            us.add("Prophetic Prism", n);
            us.add("Breeches, the Blastmaker", 1);
            them.add("Gray Ogre", n);
            us.add("Edgar, King of Figaro", 1); // Guarantee the first flip wins.
            us.hand.push("Arc Trail".into());
        }
        "otj-jumper" => {
            us.hand.push("Claim Jumper".into());
            them.add("Forest", 3);
            us.library_top = vec!["Plains".into(); n];
        }
        "otj-bonny" => {
            us.add("Bonny Pall, Clearcutter", 1);
            us.tokens.push("token.beau".into());
            us.hand = hob::distinct_cards(n, |c| {
                c.types.is_land()
                    && c.inset.is_none()
                    && c.name != "Plains"
                    && c.abilities.is_empty()
                    && c.replacement_effects.is_empty()
                    && c.statics.is_empty()
            });
            us.graveyard = us.hand.clone();
        }
        _ => unreachable!(),
    }
    for seat in [us, them] {
        seat.add("Mountain", 1);
        seat.hand.push("Lightning Bolt".into());
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let game = e.fixture_game_mut();
    game.mana_payment = [ManaPayment::Auto; 2];
    let state = &mut *game.state;
    if r.state == "otj-prairie-counters" {
        for _ in 0..r.size {
            state.players[0].mana_pool.add(&Mana::parse("WWWWW"), None);
        }
        state.players[0].mana_pool.add(&Mana::parse("1"), None);
    }
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        let kind = match state.objects[p.object.slot()].name.as_str() {
            // Keep Taii above Pyroclasm plus X. Only the Dragons match.
            "Taii Wakeen, Perfect Shot" => CounterKind::PlusOnePlusOne,
            "Gray Ogre" | "Wind Drake" | "Boggart Brute" => CounterKind::PlusOnePlusOne,
            "Zombie Token" | "Mercenary Token" | "Bear Cub" => CounterKind::PlusOnePlusOne,
            "Prophetic Prism" => CounterKind::Charge,
            s if WALKERS.contains(&s) => CounterKind::Loyalty,
            _ => continue,
        };
        p.change_counters(kind, i as i32 + 1);
    }
    match r.state.as_str() {
        "otj-taii-wakeen" => state.players[0].mana_pool.add(&Mana::parse("2R"), None),
        "otj-vraska-treasures" => state.players[0]
            .mana_pool
            .add(&Mana::parse(&format!("{}R", r.size + 1)), None),
        "otj-vial-smasher" => {
            state.players[1].life = 100;
            state.players[0].mana_pool.add(&Mana::parse("7BB"), None);
        }
        "otj-brawler-batch" | "otj-geralf" | "otj-summons" | "otj-kambal-batch" => state.players[0]
            .mana_pool
            .add(&Mana::parse(&format!("{}BB", r.size)), None),
        "otj-fblthp" | "otj-eriette" => {
            for _ in 0..=r.size {
                state.players[0].mana_pool.add(
                    &Mana::parse(if r.state == "otj-fblthp" { "RRR" } else { "WW" }),
                    None,
                );
            }
        }
        "otj-kellan-hand" => {
            use managym::{
                flow::cast_permission::PlayGrant,
                state::permission::{PlayCost, PlayDuration, PlayTerms},
            };
            let player = PlayerId(0);
            let shark = *state
                .zones
                .zone_objects(ZoneType::Hand, player)
                .iter()
                .find(|&&id| state[id].name == "Loan Shark")
                .unwrap();
            let object = game.move_object(shark, ZoneType::Exile);
            game.state.cast_permissions.grant(PlayGrant::new(
                object,
                player,
                PlayDuration::WhileInZone,
                PlayTerms {
                    cost: PlayCost::WithoutPayingManaCost,
                    ..Default::default()
                },
            ));
        }
        "otj-jumper" => {
            let cards = state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(0))
                .to_vec();
            for &card in &cards[..cards.len() - r.size] {
                state
                    .zones
                    .move_object(&state.objects, card, PlayerId(0), ZoneType::Exile);
            }
            state.players[0].mana_pool.add(&Mana::parse("2W"), None);
        }
        "otj-breeches" => {
            state.players[0].mana_pool.add(&Mana::parse("1RR"), None);
        }
        _ => {}
    }
}

fn pick(e: &mut Env) {
    choose(e, |a| matches!(a, Action::SelectCard { .. }));
}

fn attack(root: &Env, name: &str) -> Env {
    let mut e = root.fork().unwrap();
    let id = permanent(&mut e, name);
    let attacks = |a: &Action| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == id);
    e = until(e, name, |e| actions(e).iter().any(attacks));
    choose(&mut e, attacks);
    while e.action_space_kind() == Some(Kind::DeclareAttacker) {
        choose(&mut e, |a| {
            matches!(a, Action::DeclareAttacker { attack: None, .. })
        });
    }
    before_resolution(e, false)
}

// The generic batch path declines optional payments. Buy every Treasure.
pub(super) fn treasure_path(e: &mut Env, n: usize, last_payment: impl FnOnce(&Env)) -> Vec<i64> {
    let mut path = Vec::new();
    let mut paid = 0;
    let mut save = Some(last_payment);
    for _ in 0..1024 {
        if e.action_space_kind() == Some(Kind::Priority)
            && e.fixture_game_mut().state.stack_objects.is_empty()
        {
            assert_eq!(paid, n);
            assert_eq!(hob::battlefield_named(e, 0, "Savannah Lions"), n);
            return path;
        }
        let offered = actions(e);
        let next = if e.action_space_kind() == Some(Kind::PayOrNot) {
            paid += 1;
            if paid == n {
                save.take().unwrap()(e);
            }
            offered
                .iter()
                .position(|a| matches!(a, Action::PayCost { .. }))
                .unwrap()
        } else {
            offered
                .iter()
                .position(|a| matches!(a, Action::PassPriority { .. }))
                .unwrap_or(0)
        };
        path.push(next as i64);
        e.step(next as i64).unwrap();
    }
    panic!("unresolved Treasure batch")
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut record = |label: &str, e: &Env| points.push((label.into(), e.fork().unwrap()));
    match r.state.as_str() {
        "otj-taii-wakeen" | "otj-vraska-treasures" | "otj-vial-smasher" => {
            let mut e = root.fork().unwrap();
            if r.state == "otj-taii-wakeen" {
                e = follow(root, &[("activate", 0)]);
                choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
                e = settle(e);
            }
            cast(
                &mut e,
                if r.state == "otj-vial-smasher" {
                    "Rise of the Dark Realms"
                } else {
                    "Pyroclasm"
                },
            );
            let mut e = before_resolution(e, false);
            record("resolution-entry", &e);
            record("resolve-batch", &e);
            choose(&mut e, |a| matches!(a, Action::PassPriority { .. }));
            e = advance_to(e, Kind::Priority);
            assert_eq!(e.fixture_game_mut().state.stack_objects.len(), r.size);
            record("triggers", &e);
            if r.state == "otj-vraska-treasures" {
                treasure_path(&mut e, r.size, |e| record("payment", e));
                let next_turn = e.fixture_game_mut().state.turn.turn_number + 2;
                e = until(e, "untapped Treasures", |e| {
                    let turn = &e.fixture_game_mut().state.turn;
                    turn.turn_number == next_turn && turn.current_step_kind() == StepKind::Main
                });
                e.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
                record("treasures", &e);
                cast(&mut e, "Gray Ogre");
                assert!(actions(&mut e)
                    .iter()
                    .any(|a| matches!(a, Action::TapForMana { .. })));
                record("spend", &e);
            }
        }
        "otj-roxanne-tokens" | "otj-selvala-powers" => {
            let mut manual = root.fork().unwrap();
            manual.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            record("manual", &manual);
            cast(&mut manual, "Gray Ogre");
            record("payment", &manual);
        }
        "otj-prairie-counters" => {
            let mut e = root.fork().unwrap();
            let dog = permanent(&mut e, "Prairie Dog");
            let bard = permanent(&mut e, "Raucous Entertainer");
            for _ in 0..r.size {
                choose(
                    &mut e,
                    |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == dog),
                );
                e = settle(e);
            }
            choose(
                &mut e,
                |a| matches!(a, Action::ActivateAbility { permanent, .. } if *permanent == bard),
            );
            let e = before_resolution(e, false);
            record("resolution", &e);
            let mut e = follow(&e, &[("resolve", 0)]);
            assert_eq!(e.action_count().unwrap(), 2);
            record("ordering", &e);
            // A +1 before doubling can leave another ordering decision on the same creature.
            for _ in 0..r.size * r.size {
                assert!(matches!(
                    e.fixture_game_mut()
                        .state
                        .suspended_decision
                        .as_ref()
                        .map(|s| &s.decision),
                    Some(managym::flow::decision::Decision::OrderReplacement { .. })
                ));
                let mut next = e.fork().unwrap();
                next.step(0).unwrap();
                if next.action_space_kind() == Some(Kind::Priority) {
                    record("commit", &e);
                    e = next;
                    break;
                }
                e = next;
            }
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| p.counter_count(CounterKind::PlusOnePlusOne) > 0)
                    .count(),
                r.size
            );
        }
        "otj-jasper-exile" => {
            let mut main = until(root.fork().unwrap(), "Jasper main phase", |e| {
                let g = e.fixture_game_mut();
                g.state.cast_permissions.grants.len() == r.size
                    && g.state.turn.current_step_kind() == StepKind::Main
            });
            assert_eq!(
                actions(&mut main)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                r.size + 1
            );
            record("granted", &main);
        }
        "otj-kellan-hand" | "otj-lazav-graveyards" => {
            let mut e = root.fork().unwrap();
            if r.state == "otj-kellan-hand" {
                let shark = e
                    .fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Exile, PlayerId(0))[0];
                choose(
                    &mut e,
                    |a| matches!(a, Action::CastSpell {object, ..} if *object == shark),
                );
            } else {
                cast(&mut e, "Lightning Bolt");
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: Target::Player(PlayerId(1)),
                            ..
                        }
                    )
                });
            }
            let mut trigger = until(e, "trigger above spell", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 2 && g.state.priority.consecutive_passes == 1
            });
            record("resolution-trigger", &trigger);
            choose(&mut trigger, |a| matches!(a, Action::PassPriority { .. }));
            let picks = actions(&mut trigger)
                .iter()
                .filter(|a| matches!(a, Action::SelectCard { .. }))
                .count();
            assert_eq!(
                picks,
                if r.state == "otj-kellan-hand" {
                    r.size - r.size / 4
                } else {
                    r.size
                }
            );
            record("pick", &trigger);
        }
        "otj-static-hand" => {}
        "otj-ghired" | "otj-ertha" => {
            let mut e = follow(root, &[("activate", 0)]);
            assert!(e.action_count().unwrap() >= r.size);
            record("targets", &e);
            choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            if r.state == "otj-ertha" {
                record("retarget", &advance_to(e, Kind::ChooseTarget));
            } else {
                record("resolution", &before_resolution(e, false));
            }
        }
        "otj-brawler-batch" | "otj-geralf" | "otj-summons" | "otj-kambal-batch" => {
            let mut e = root.fork().unwrap();
            cast(&mut e, "Dread Summons");
            choose(
                &mut e,
                |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == r.size),
            );
            let mut e = before_resolution(e, false);
            let prior = e.fixture_game_mut().state.turn.entered_this_turn.len();
            record("resolution-entry", &e);
            record("resolve-batch", &e);
            choose(&mut e, |a| matches!(a, Action::PassPriority { .. }));
            assert_eq!(
                e.fixture_game_mut().state.turn.entered_this_turn.len(),
                prior + r.size
            );
            if r.state == "otj-kambal-batch" {
                let mut copy = before_resolution(e, false);
                record("resolution-trigger", &copy);
                choose(&mut copy, |a| matches!(a, Action::PassPriority { .. }));
                assert_eq!(hob::battlefield_named(&mut copy, 1, "Zombie"), r.size);
            } else if r.state != "otj-summons" {
                record("triggers", &e);
                let last = until(e, "last Zombie trigger", |e| {
                    let g = e.fixture_game_mut();
                    g.state.stack_objects.len() == 1 && g.state.priority.consecutive_passes == 1
                });
                record("resolution-trigger", &last);
            }
        }
        "otj-fblthp" => {
            let mut e = root.fork().unwrap();
            for _ in 0..r.size {
                choose(&mut e, |a| matches!(a, Action::Plot { granted: true, .. }));
            }
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::Plot { .. }))
                    .count(),
                2
            );
            record("plotted", &e);
        }
        "otj-eriette" => {
            let mut e = root.fork().unwrap();
            let hosts: Vec<_> = {
                let state = &e.fixture_game_mut().state;
                state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| state[p.object].name == "Bear Cub")
                    .map(|p| state.permanent_of(p.object).unwrap())
                    .collect()
            };
            assert_eq!(hosts.len(), r.size);
            for host in hosts {
                cast(&mut e, "Pacifism");
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(p), .. } if *p == host),
                );
                e = settle(e);
                assert_eq!(
                    e.fixture_game_mut().state.permanents[host]
                        .as_ref()
                        .unwrap()
                        .controller,
                    PlayerId(0)
                );
            }
            record("control", &e);
        }
        "otj-tithes" => record("attack", &combat(root, false).unwrap()),
        "otj-block-tax" | "otj-block-free" => {
            let mut e = combat(root, true).unwrap();
            record("block", &e);
            // Leave one paid slot. A fresh menace pair no longer fits.
            for _ in 1..r.size / 2 {
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::DeclareBlocker {
                            attacker: Some(_),
                            ..
                        }
                    )
                });
            }
            record("prefix", &e);
        }
        "otj-akul" => {
            let mut e = follow(root, &[("activate", 0)]);
            record("sacrifice", &e);
            for _ in 0..3 {
                pick(&mut e);
            }
            let hand = advance_to(e, Kind::LookAndSelect);
            record("hand", &hand);
        }
        "otj-calamity"
        | "otj-felidar"
        | "otj-gitrog-saddlers"
        | "otj-possum-saddlers"
        | "otj-fortune"
        | "otj-beaver" => {
            let mut e = follow(root, &[("activate", 0)]);
            record("saddle", &e);
            let calamity = r.state == "otj-calamity";
            for _ in 0..if r.state == "otj-felidar" { 1 } else { r.size } {
                pick(&mut e);
            }
            if e.action_space_kind() == Some(Kind::LookAndSelect) {
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            }
            let mut ready = settle(e);
            if matches!(
                r.state.as_str(),
                "otj-gitrog-saddlers" | "otj-possum-saddlers" | "otj-fortune" | "otj-beaver"
            ) {
                assert_eq!(
                    ready.fixture_game_mut().state.turn.saddled_this_turn.len(),
                    r.size
                );
                let name = if r.state == "otj-gitrog-saddlers" {
                    "The Gitrog, Ravenous Ride"
                } else if r.state == "otj-possum-saddlers" {
                    "Rambling Possum"
                } else if r.state == "otj-fortune" {
                    "Fortune, Loyal Steed"
                } else {
                    "Giant Beaver"
                };
                let mut e = until(ready, name, |e| {
                    e.action_space_kind() == Some(Kind::DeclareAttacker)
                });
                let id = permanent(&mut e, name);
                choose(
                    &mut e,
                    |a| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == id),
                );
                if r.state == "otj-gitrog-saddlers" {
                    e = advance_to(e, Kind::Modal);
                    record("sacrifice", &e);
                    e = advance_to(e, Kind::LookAndSelect);
                    assert!(e.action_count().unwrap() >= r.size);
                    record("saddlers", &e);
                    pick(&mut e);
                    e = advance_to(e, Kind::LookAndSelect);
                    assert!(e.action_count().unwrap() >= r.size);
                    record("lands", &e);
                    return points;
                } else if r.state == "otj-possum-saddlers" {
                    e = before_resolution(e, false);
                    record("resolution", &e);
                    e = advance_to(e, Kind::LookAndSelect);
                } else if r.state == "otj-fortune" {
                    e = until(e, "end of combat", |e| {
                        let g = e.fixture_game_mut();
                        g.state.turn.current_step_kind() == StepKind::EndOfCombat
                            && !g.state.stack_objects.is_empty()
                            && g.state.priority.consecutive_passes == 1
                    });
                    record("resolution", &e);
                    e = advance_to(e, Kind::LookAndSelect);
                } else {
                    e = advance_to(e, Kind::ChooseTarget);
                }
                assert!(e.action_count().unwrap() >= r.size);
                record("saddlers", &e);
                return points;
            }
            if calamity {
                assert_eq!(
                    ready.fixture_game_mut().state.turn.saddled_this_turn.len(),
                    r.size
                );
            } else {
                let trigger = until(ready, "Sureshot trigger", |e| {
                    let g = e.fixture_game_mut();
                    g.state.turn.current_step_kind() == StepKind::BeginningOfCombat
                        && !g.state.stack_objects.is_empty()
                        && g.state.priority.consecutive_passes == 1
                });
                record("resolution-trigger", &trigger);
                ready = settle(trigger);
            }
            let trigger = attack(
                &ready,
                if calamity {
                    "Calamity, Galloping Inferno"
                } else {
                    "Bounding Felidar"
                },
            );
            record("resolution", &trigger);
            if calamity {
                let mut first = advance_to(trigger, Kind::LookAndSelect);
                record("first", &first);
                pick(&mut first);
                let mut second = advance_to(first, Kind::LookAndSelect);
                record("second", &second);
                pick(&mut second);
                let mut copies = settle(second);
                assert_eq!(
                    hob::battlefield_named(&mut copies, 0, "Gray Ogre"),
                    r.size + 2
                );
                let end = until(copies, "sacrifice", |e| {
                    e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
                });
                record("end", &end);
                let last = before_resolution(end, false);
                record("resolution-trigger", &last);
                assert_eq!(
                    hob::battlefield_named(&mut settle(last), 0, "Gray Ogre"),
                    r.size
                );
            }
        }
        "otj-jumper" => {
            let mut e = root.fork().unwrap();
            cast(&mut e, "Claim Jumper");
            for label in ["first", "second"] {
                e = advance_to(e, Kind::LookAndSelect);
                record(label, &e);
                pick(&mut e);
            }
            assert_eq!(hob::battlefield_named(&mut settle(e), 0, "Plains"), 2);
        }
        "otj-bonny" => {
            let trigger = attack(root, "Bonny Pall, Clearcutter");
            record("resolution", &trigger);
            let mut e = advance_to(trigger, Kind::LookAndSelect);
            record("land", &e);
            pick(&mut e);
            record("settled", &settle(e));
        }
        "otj-breeches" => {
            let mut e = root.fork().unwrap();
            for spell in ["Lightning Bolt", "Arc Trail"] {
                cast(&mut e, spell);
                for &seat in if spell == "Arc Trail" {
                    &[1, 0][..]
                } else {
                    &[1][..]
                } {
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ChooseTarget { target: Target::Player(PlayerId(p)), .. } if *p == seat),
                    );
                }
                if spell == "Lightning Bolt" {
                    e = settle(e);
                }
            }
            e = advance_to(e, Kind::LookAndSelect);
            record("artifact", &e);
            pick(&mut e);
            let targets = advance_to(e, Kind::ChooseTarget);
            record("retarget", &targets);
        }
        _ => unreachable!(),
    }
    points
}
