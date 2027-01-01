use super::{
    actions, before_resolution, damage, follow,
    msh::{choose, permanent},
    msh_connive::cast,
    until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{card::SpellProfile, player::ManaPayment};

const MULTIVERSE: &str = "bro_one_with_the_multiverse_multi_copy";
const PAINLANDS: &str = "bro_painland_mana_suffix_payment";
const WARFARE: &str = "bro_mechanized_warfare_stacked_replacements";
const CLAWS: &str = "bro_dredging_claw_mass_graveyard_etb";

pub(super) const STATES: &[State] = &[
    State::new(MULTIVERSE, "N copies of One with the Multiverse, two hand spells and a library-top Phyrexian Fleshgorger"),
    State::new(PAINLANDS, "Siege Rhino and Bloodbraid Elf with N untapped BRO painlands"),
    State::new(WARFARE, "N Mechanized Warfares modifying divided Fire and blocked Gray Ogre damage"),
    State::new(CLAWS, "Rise of the Dark Realms returns two creatures beside N Dredging Claws"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    match name {
        MULTIVERSE => {
            a.add("One with the Multiverse", n);
            a.add("Island", 1);
            a.hand.extend(["Gray Ogre".into(), "Hill Giant".into()]);
            a.library_top.push("Phyrexian Fleshgorger".into());
        }
        PAINLANDS => {
            a.cycle(&["Battlefield Forge", "Brushland", "Llanowar Wastes"], n);
            a.hand
                .extend(["Siege Rhino".into(), "Bloodbraid Elf".into()]);
        }
        WARFARE | CLAWS => {
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
            if name == WARFARE {
                a.add("Mechanized Warfare", n);
                a.add("Gray Ogre", 1);
                a.add("Mountain", 2);
                a.hand.push("Fire // Ice".into());
                b.add("Hill Giant", 1);
            } else {
                a.add("Dredging Claw", n);
                a.add("Swamp", 9);
                a.hand.push("Rise of the Dark Realms".into());
                a.graveyard
                    .extend(["Gray Ogre".into(), "Hill Giant".into()]);
            }
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(_: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment[0] = ManaPayment::Auto;
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let mut points = vec![];
    match r.state.as_str() {
        MULTIVERSE => {
            let casts = actions(&mut env)
                .iter()
                .filter(|a| matches!(a, Action::CastSpell { .. }))
                .count();
            assert_eq!(casts, 4 * r.size);
            points.push(("priority".into(), env));
        }
        PAINLANDS => {
            points.push(("priority".into(), root.fork().unwrap()));
            env.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            cast(&mut env, "Siege Rhino");
            assert!(actions(&mut env)
                .iter()
                .any(|a| matches!(a, Action::TapForMana { .. })));
            points.push(("payment".into(), env));
        }
        WARFARE => {
            points.push(("damage".into(), damage(root).unwrap()));
            let blocker = permanent(&mut env, "Hill Giant");
            choose(&mut env, |a| {
                matches!(
                    a,
                    Action::CastSpell {
                        profile: SpellProfile::SplitLeft,
                        ..
                    }
                )
            });
            for recipient in [Target::Player(PlayerId(1)), Target::Permanent(blocker)] {
                choose(
                    &mut env,
                    |a| matches!(a, Action::ChooseTarget { target, .. } if *target == recipient),
                );
            }
            points.push(("resolution".into(), before_resolution(env, false)));
        }
        CLAWS => {
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut order = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(actions(&mut order).len(), 2 * r.size);
            points.push(("resolution".into(), resolution));
            points.push(("order".into(), order.fork().unwrap()));
            let attach = until(order, "optional attachment", |e| {
                e.action_space_kind() == Some(ActionSpaceKind::Modal)
            });
            points.push(("attach".into(), attach));
        }
        _ => unreachable!(),
    }
    points
}
