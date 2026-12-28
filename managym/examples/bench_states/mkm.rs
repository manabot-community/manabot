use super::{
    actions, advance_to, before_resolution, combat, follow, settle, until, Action, ActionSpaceKind,
    CounterKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{
        ability::AbilitySet,
        card::{Keyword, Keywords, Restriction, SpellProfile, StaticAbility, StaticScope},
        effect::{Affected, ContinuousEffect, EffectDuration, Modification},
        mana::{Mana, ManaCost},
        permanent::Designation,
        player::ManaPayment,
        predicate::GraveyardArrival,
    },
};

pub(super) const STATES: &[State] = &[
    State::new(
        "mkm-delve",
        "Treasure Cruise beside Scene of the Crime and Polygraph Orb with 3N graveyard cards",
    ),
    State::new(
        "mkm-inheritance",
        "Pyroclasm hits N creatures, granting access to 2N exiled cards",
    ),
    State::new(
        "mkm-dots",
        "Connecting the Dots returns N face-down cards after N attackers",
    ),
    State::new(
        "mkm-voltstrider",
        "Kylox's Voltstrider attacks with N linked spells and fresh evidence",
    ),
    State::new("mkm-maze", "Lost in the Maze taps half of N creatures"),
    State::new(
        "mkm-masquerade",
        "Wrath of God kills N impostors beside Illicit Masquerade",
    ),
    State::new(
        "mkm-tokens",
        "Declare attacks with N tokens, alternating Soldiers and Goblins",
    ),
    State::new("mkm-dress-down","As mkm-disguise with Dress Down removing abilities from creatures but not face-up Equipment"),
    State::new(
        "mkm-disguise",
        "N Concealed Weapons cast face down under four Assemble the Players",
    ),
    State::new("mkm-expose", "Expose the Culprit cloaks N Gray Ogres given disguise"),
    State::new("mkm-officious", "Officious Interrogation investigates for N creatures split across both players"),
    State::new("mkm-robbery", "Outrageous Robbery exiles N Lightning Bolts face down with mana to cast them"),
    State::new("mkm-reenact", "Reenact the Crime targets Demand Answers among N discarded nonlands with a card to discard"),
    State::new("mkm-eliminate", "Eliminate the Impossible removes suspicion from N opposing Gray Ogres"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "mkm-expose" => {
            a.add("Gray Ogre", n);
            a.hand.push("Expose the Culprit".into());
        }
        "mkm-officious" => {
            a.add("Gray Ogre", n / 2);
            b.add("Gray Ogre", n - n / 2);
            a.hand.push("Officious Interrogation".into());
        }
        "mkm-robbery" => {
            b.library_top = vec!["Lightning Bolt".into(); n];
            a.hand.push("Outrageous Robbery".into());
        }
        "mkm-reenact" => {
            a.graveyard = [
                "Demand Answers",
                "Lightning Bolt",
                "Counterspell",
                "Shivan Dragon",
                "Giant Growth",
                "Day of Judgment",
                "Pyroclasm",
                "Wrath of God",
            ]
            .iter()
            .chain(super::CREATURES)
            .cycle()
            .take(n)
            .map(|card| (*card).into())
            .collect();
            a.hand = vec!["Reenact the Crime".into(), "Forest".into()];
        }
        "mkm-eliminate" => {
            b.add("Gray Ogre", n);
            a.hand.push("Eliminate the Impossible".into());
        }
        "mkm-delve" => {
            a.add("Scene of the Crime", 1);
            a.add("Polygraph Orb", 1);
            a.add("Gray Ogre", 1);
            a.add("Island", 1);
            a.fill_graveyard(3 * n);
            a.hand.push("Treasure Cruise".into());
        }
        "mkm-inheritance" => {
            for card in ["Expedited Inheritance", "Chalk Outline", "Soul Enervation"] {
                a.add(card, 1);
            }
            a.add("Gray Ogre", n);
            a.add("Mountain", 1);
            a.hand.push("Pyroclasm".into());
            a.library_top = vec!["Lightning Bolt".into(); 2 * n];
        }
        "mkm-dots" => {
            a.add("Connecting the Dots", 1);
            a.add("Mountain", 2);
            a.add("Gray Ogre", n);
            a.hand.push("Forest".into());
            a.library_top = vec!["Gray Ogre".into(); n];
        }
        "mkm-voltstrider" => {
            a.add("Kylox's Voltstrider", 1);
            a.add("Mountain", 1);
            a.graveyard = vec!["Lightning Bolt".into(); n];
            a.graveyard.push("Shivan Dragon".into());
        }
        "mkm-maze" => {
            a.add("Gray Ogre", n);
            a.hand.push("Lost in the Maze".into());
        }
        "mkm-masquerade" => {
            a.add("Illicit Masquerade", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Wrath of God".into());
        }
        "mkm-tokens" => a.cycle(&["token.soldier", "token.goblin_1_1_r"], n),
        "mkm-disguise" | "mkm-dress-down" => {
            a.add("Assemble the Players", 4);
            if name == "mkm-dress-down" {
                a.add("Dress Down", 1);
            }
            a.add("Mountain", 1);
            a.hand = vec!["Concealed Weapon".into(); n];
            a.library_top.push("Concealed Weapon".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "mkm-expose" => {
            // As in the card witness, grant disguise to a creature for mode two.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if p.controller != PlayerId(0) {
                    continue;
                }
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                state.objects[p.object.slot()]
                    .statics
                    .push(StaticAbility::Disguise(ManaCost::parse("{1}")));
            }
            "3R"
        }
        "mkm-officious" => "2WUWU",
        "mkm-robbery" => "66BB",
        "mkm-reenact" => {
            let state = &mut *g.state;
            for &object in state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .iter()
            {
                state
                    .turn
                    .record_graveyard_arrival(object, GraveyardArrival::Discarded);
            }
            "1UUU"
        }
        "mkm-eliminate" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name != "Gray Ogre" {
                    continue;
                }
                p.set_designation(Designation::Suspected, true);
                let timestamp = state.id_gen.next_timestamp();
                for modification in [
                    Modification::AddKeywords(Keywords::of(&[Keyword::Menace])),
                    Modification::GrantStatic(Box::new(StaticAbility::restriction(
                        StaticScope::This,
                        Restriction::CantBlock,
                    ))),
                ] {
                    state.effects.push(ContinuousEffect {
                        timestamp,
                        source: None,
                        controller: p.controller,
                        affected: Affected::Object(p.object),
                        modification,
                        duration: EffectDuration::WhileAffectedHasDesignation(
                            Designation::Suspected,
                        ),
                        source_object: None,
                    });
                }
            }
            "3U"
        }
        "mkm-inheritance" => "1RRR",
        "mkm-maze" => {
            // Distinct targets keep each pick visible under trivial skipping.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                }
            }
            "12UU"
        }
        "mkm-masquerade" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::Impostor, 1);
                }
            }
            "2WW"
        }
        "mkm-disguise" | "mkm-dress-down" => "60R",
        "mkm-voltstrider" => {
            let source = g.state.zones.battlefield_objects(PlayerId(0))[0];
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            let turn = g.state.turn.turn_number;
            for card in g
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec()
            {
                if g.state[card].name == "Lightning Bolt" {
                    let exiled_object = g.move_object(card, ZoneType::Exile);
                    g.state.exile_links.push(ExileLink {
                        source,
                        ability_set,
                        exiled_object,
                        turn,
                        returns: ExileReturn::Never,
                    });
                }
            }
            return;
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = Vec::new();
    let n = r.size;
    match r.state.as_str() {
        "mkm-expose" | "mkm-officious" | "mkm-robbery" | "mkm-reenact" | "mkm-eliminate" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            let mut cast = follow(root, &[("cast", 0)]);
            match r.state.as_str() {
                "mkm-robbery" => {
                    super::msh::choose(
                        &mut cast,
                        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
                    );
                }
                "mkm-officious" => {
                    for _ in 0..2 {
                        super::msh::choose(&mut cast, |a| matches!(a, Action::ChooseTarget { .. }));
                    }
                }
                "mkm-reenact" => {
                    assert_eq!(
                        cast.action_space_kind(),
                        Some(ActionSpaceKind::ChooseTarget)
                    );
                    rows.push(("targets".into(), cast.fork().unwrap()));
                    let state = &cast.fixture_game_mut().state;
                    let demand = state
                        .zones
                        .zone_objects(ZoneType::Graveyard, PlayerId(0))
                        .iter()
                        .copied()
                        .find(|&id| state[id].name == "Demand Answers")
                        .unwrap();
                    super::msh::choose(
                        &mut cast,
                        |a| matches!(a,Action::ChooseTarget { target: super::Target::GraveyardCard(id),.. } if *id == demand),
                    );
                }
                _ => {}
            }
            let resolution = before_resolution(cast, false);
            let mut after = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            match r.state.as_str() {
                "mkm-expose" => {
                    rows.push(("first".into(), after.fork().unwrap()));
                    for left in (1..=n).rev() {
                        let offers = actions(&mut after);
                        let mut picks = offers
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| matches!(a, Action::SelectCard { .. }));
                        assert_eq!(picks.clone().count(), left);
                        if left == 1 {
                            rows.push(("last".into(), after.fork().unwrap()));
                        }
                        after.step(picks.next().unwrap().0 as i64).unwrap();
                    }
                    after = settle(after);
                }
                "mkm-robbery" => assert_eq!(
                    after
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(1))
                        .len(),
                    n
                ),
                "mkm-officious" => {
                    // Interchangeable Clues can share a single activation offer.
                    let state = &after.fixture_game_mut().state;
                    assert_eq!(
                        state
                            .zones
                            .battlefield_objects(PlayerId(0))
                            .iter()
                            .filter(|&&id| state[id].name == "Clue Token")
                            .count(),
                        n
                    );
                }
                "mkm-eliminate" => {
                    assert_eq!(after.fixture_game_mut().state.effects.iter().count(), n)
                }
                _ => {}
            }
            rows.push(("after".into(), after));
        }
        "mkm-disguise" | "mkm-dress-down" => {
            let mut e = root.fork().unwrap();
            for _ in 0..n {
                let i = actions(&mut e)
                    .iter()
                    .position(|a| {
                        matches!(
                            a,
                            Action::CastSpell {
                                profile: SpellProfile::FaceDown,
                                ..
                            }
                        )
                    })
                    .unwrap();
                e.step(i as i64).unwrap();
                e = settle(e);
            }
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::TurnFaceUp { .. }))
                    .count(),
                n
            );
            rows.push(("priority".into(), e));
        }
        "mkm-delve" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            rows.push(("payment".into(), follow(root, &[("cast", 0)])));
        }
        "mkm-tokens" | "mkm-dots" | "mkm-voltstrider" => {
            let mut e = root.fork().unwrap();
            if r.state == "mkm-voltstrider" {
                e = settle(follow(root, &[("activate", 0)]));
            }
            let mut attack = combat(&e, false).unwrap();
            if r.state == "mkm-voltstrider" {
                rows.push((
                    "resolution".into(),
                    before_resolution(follow(&attack, &[("attack", 0)]), false),
                ));
            } else {
                for _ in 0..n {
                    attack = follow(&attack, &[("attack", 0)]);
                }
                if r.state == "mkm-dots" {
                    let mut linked = settle(attack);
                    assert_eq!(linked.fixture_game_mut().state.exile_links.len(), n);
                    rows.push((
                        "resolution".into(),
                        before_resolution(follow(&linked, &[("activate", 0)]), false),
                    ));
                } else {
                    rows.push(("attacking".into(), attack));
                }
            }
        }
        "mkm-maze" => {
            let mut e = follow(root, &[("cast", 0)]);
            let i = actions(&mut e)
                .iter()
                .position(|a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n / 2))
                .unwrap();
            e.step(i as i64).unwrap();
            let targets = advance_to(e, ActionSpaceKind::ChooseTarget);
            rows.push(("targets".into(), targets.fork().unwrap()));
            rows.push(("tapped".into(), settle(targets)));
        }
        "mkm-inheritance" | "mkm-masquerade" => {
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            let after = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            if r.state == "mkm-inheritance" {
                let grants = until(after, "all grants", |e| {
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(0))
                        .len()
                        == 2 * n
                });
                assert_eq!(grants.current_agent_index(), Some(0));
                rows.push(("granted".into(), grants));
            } else {
                rows.push((
                    "targets".into(),
                    advance_to(after, ActionSpaceKind::ChooseTarget),
                ));
            }
        }
        _ => unreachable!(),
    }
    rows
}
