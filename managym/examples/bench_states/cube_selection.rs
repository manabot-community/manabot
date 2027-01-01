use super::{
    advance_to, before_resolution, follow, msh::choose, until, Action, ActionSpaceKind, Env,
    PlayerId, Recipe, Seat, State, StepKind, ZoneType,
};
use managym::state::{
    card::CardType,
    effect::{Affected, EffectDuration, Modification},
    mana::Mana,
    player::ManaPayment,
};

pub(super) const STATES: &[State] = &[
    State::new(
        "outcome-targets",
        "Paradoxical Outcome returns N Gray Ogres and draws N",
    ),
    State::new(
        "breach-layers",
        "N Phyrexian grants alongside N artifact type grants",
    ),
    State::new(
        "breach-graves",
        "Breach the Multiverse with N creatures in each graveyard",
    ),
    State::new(
        "consultation-name",
        "Demonic Consultation names an absent card with N extra library cards",
    ),
    State::new(
        "hermit-reveal",
        "Hermit Druid reveals N creatures before a basic",
    ),
    State::new(
        "gix-destroy",
        "Gix's Command destroys N creatures before choosing up to two",
    ),
    State::new("gix-ties", "Gix's Command faces N tied greatest powers"),
    State::new(
        "transmute-search",
        "Transmute Artifact among N mana rocks, N Islands and N library artifacts",
    ),
    State::new(
        "ritual-sacrifice",
        "Birthing Ritual looks at seven alongside N creatures",
    ),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.hand.push("Lightning Bolt".into());
    b.add("Mountain", 1);
    let spell = match name {
        "outcome-targets" => {
            a.add("Gray Ogre", n);
            a.library_top = vec!["Forest".into(); n];
            "Paradoxical Outcome"
        }
        "breach-layers" => {
            a.add("Gray Ogre", n);
            return;
        }
        "breach-graves" => {
            a.graveyard = ["Gray Ogre", "Hill Giant"]
                .into_iter()
                .cycle()
                .take(n)
                .map(String::from)
                .collect();
            b.graveyard = a.graveyard.clone();
            "Breach the Multiverse"
        }
        "consultation-name" => {
            a.library_top = vec!["Gray Ogre".into(); n];
            "Demonic Consultation"
        }
        "hermit-reveal" => {
            a.add("Hermit Druid", 1);
            a.library_top = vec!["Gray Ogre".into(); n];
            return;
        }
        "gix-destroy" => {
            a.add("Gray Ogre", n);
            a.graveyard = vec!["Gray Ogre".into(); n];
            "Gix's Command"
        }
        "gix-ties" => {
            b.cycle(&["Hill Giant", "War Mammoth"], n);
            "Gix's Command"
        }
        "transmute-search" => {
            a.cycle(&["Sol Ring", "Mind Stone"], n);
            a.add("Island", n);
            a.library_top = vec!["Myr Battlesphere".into(); n];
            "Transmute Artifact"
        }
        "ritual-sacrifice" => {
            a.add("Birthing Ritual", 1);
            a.add("Gray Ogre", n);
            a.library_top = vec!["Bear Cub".into(); 7];
            return;
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    let me = PlayerId(0);
    g.mana_payment = [ManaPayment::Auto; 2];
    let pool = match r.state.as_str() {
        "breach-layers" => {
            for id in g.state.zones.battlefield_objects(me).to_vec() {
                for change in [
                    Modification::AddSubtypes(vec!["Phyrexian".into()]),
                    Modification::AddTypes(vec![CardType::Artifact]),
                ] {
                    g.apply_continuous(
                        None,
                        me,
                        [Affected::Object(id)],
                        change,
                        EffectDuration::Indefinite,
                    );
                }
            }
            return;
        }
        "outcome-targets" => "3U",
        "breach-graves" => "5BB",
        "consultation-name" => "B",
        "hermit-reveal" => "G",
        "gix-destroy" | "gix-ties" => "3BB",
        "transmute-search" => "UU",
        "ritual-sacrifice" => return,
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let name = r.state.as_str();
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut e = match name {
        "breach-layers" => return points,
        "ritual-sacrifice" => until(root.fork().unwrap(), "ritual", |e| {
            e.fixture_game_mut().state.turn.current_step_kind() == StepKind::End
                && !e.fixture_game_mut().state.stack_objects.is_empty()
        }),
        "hermit-reveal" => follow(root, &[("activate", 0)]),
        _ => follow(root, &[("cast", 0)]),
    };
    match name {
        "outcome-targets" => {
            for i in 0..r.size {
                if i == 0 || i == r.size / 2 {
                    points.push((format!("target-{i}"), e.fork().unwrap()));
                }
                choose(&mut e, |a| matches!(a, Action::ChooseTarget { .. }));
            }
        }
        "gix-destroy" | "gix-ties" => {
            points.push(("modes".into(), e.fork().unwrap()));
            for m in [1, if name == "gix-destroy" { 2 } else { 3 }] {
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == m),
                );
            }
        }
        _ => (),
    }
    let resolution = before_resolution(advance_to(e, ActionSpaceKind::Priority), false);
    points.push(("resolution".into(), resolution.fork().unwrap()));
    if !matches!(name, "outcome-targets" | "hermit-reveal") {
        let mut choice = follow(&resolution, &[("resolve", 0)]);
        points.push(("choice".into(), choice.fork().unwrap()));
        if name == "consultation-name" {
            // The catalog is paged. Only the last naming step reveals the library.
            loop {
                assert_eq!(choice.action_space_kind(), Some(ActionSpaceKind::Modal));
                let mut next = follow(&choice, &[("choice", 0)]);
                if next.action_space_kind() != Some(ActionSpaceKind::Modal) {
                    assert!(next
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Library, PlayerId(0))
                        .is_empty());
                    points.push(("reveal".into(), choice));
                    return points;
                }
                choice = next;
            }
        }
        if matches!(name, "transmute-search" | "ritual-sacrifice") {
            choose(&mut choice, |a| matches!(a, Action::SelectCard { .. }));
            points.push(("library".into(), choice.fork().unwrap()));
            if name == "transmute-search" {
                choose(&mut choice, |a| matches!(a, Action::SelectCard { .. }));
                points.push(("payment".into(), choice));
            }
        }
    }
    points
}
