use super::{
    actions, before_resolution, damage, follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{
    card::{Keyword, SpellProfile},
    player::ManaPayment,
};

const MULTIVERSE: &str = "bro_one_with_the_multiverse_multi_copy";
const PAINLANDS: &str = "bro_painland_mana_suffix_payment";
const WARFARE: &str = "bro_mechanized_warfare_stacked_replacements";
const CLAWS: &str = "bro_dredging_claw_mass_graveyard_etb";

const BEARER: &str = "bro_battery_bearer";
const STALWART: &str = "bro_stalwart_partners";
const SERPENT: &str = "bro_bladecoil_payment";
const CHAMPION: &str = "bro_champion_payment";
const DRAGON: &str = "bro_dragon_pump";
const TROOPER: &str = "bro_paratrooper_pump";
const PROXY: &str = "bro_proxy_targets";

pub(super) const STATES: &[State] = &[
    State::new(BEARER, "Battery Bearer grants restricted mana to N creatures with Juggernaut and Divination in hand"),
    State::new(STALWART, "Two Citanul Stalwarts cast Baleful Strix using N tap partners"),
    State::sized(SERPENT, "Bladecoil Serpent with N mixed lands, auto and manual X payment", &[8, 16, 24]),
    State::sized(CHAMPION, "Clay Champion with N mixed lands, auto and manual X payment", &[8, 16, 24]),
    State::new(DRAGON, "Artificer's Dragon pumps N artifact creatures for the third time"),
    State::new(TROOPER, "Ambush Paratrooper pumps N artifact creatures for the third time"),
    State::new(PROXY, "Arcane Proxy enters with N legal graveyard targets and offers a free copy"),
    State::new(MULTIVERSE, "N copies of One with the Multiverse, two hand spells and a library-top Phyrexian Fleshgorger"),
    State::new(PAINLANDS, "Siege Rhino and Bloodbraid Elf with N untapped BRO painlands"),
    State::new(WARFARE, "N Mechanized Warfares modifying divided Fire and blocked Gray Ogre damage"),
    State::new(CLAWS, "Rise of the Dark Realms returns two creatures beside N Dredging Claws"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    match name {
        BEARER | STALWART => {
            // Distinct bodies keep payment choices visible without adding mana sources.
            a.battlefield = super::hob::distinct_cards(n, |c| {
                c.types.is_creature()
                    && c.supertypes.is_empty()
                    && c.inset.is_none()
                    && c.toughness.unwrap_or_default() > 0
                    && c.abilities.is_empty()
                    && c.activated_abilities.is_empty()
                    && c.mana_abilities.is_empty()
                    && !c.keywords.has(Keyword::Daybound)
                    && c.statics.is_empty()
                    && c.replacement_effects.is_empty()
            });
            if name == BEARER {
                a.add("Battery Bearer", 1);
                a.add("Island", 1);
                a.hand.extend(["Juggernaut".into(), "Divination".into()]);
            } else {
                a.add("Citanul Stalwart", 2);
                a.hand.push("Baleful Strix".into());
            }
        }
        SERPENT | CHAMPION => {
            if name == SERPENT {
                a.cycle(&["Island", "Swamp", "Mountain"], n);
                a.hand.push("Bladecoil Serpent".into());
            } else {
                a.cycle(&["Forest", "Plains"], n);
                a.hand.push("Clay Champion".into());
            }
        }
        DRAGON | TROOPER | PROXY => {
            b.add("Mountain", 1);
            b.hand.push("Lightning Bolt".into());
            if name == PROXY {
                a.add("Plains", 7);
                a.hand.push("Arcane Proxy".into());
                a.graveyard = super::hob::distinct_cards(n, |c| {
                    c.types.is_instant()
                        && c.inset.is_none()
                        && c.mana_cost.as_ref().is_some_and(|m| m.mana_value <= 4)
                });
            } else {
                a.add("Juggernaut", n);
                if name == DRAGON {
                    a.add("Artificer's Dragon", 1);
                    a.add("Mountain", 3);
                } else {
                    a.add("Ambush Paratrooper", 1);
                    a.add("Plains", 15);
                }
            }
        }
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
        BEARER | STALWART => {
            assert_eq!(
                actions(&mut env)
                    .iter()
                    .filter(|a| matches!(a, Action::CastSpell { .. }))
                    .count(),
                1
            );
            points.push(("priority".into(), root.fork().unwrap()));
            env.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            let mut payment = follow(&env, &[("cast", 0)]);
            if r.state == STALWART {
                // Equivalent Stalwarts skip directly to the partner choice.
                assert_eq!(
                    actions(&mut payment)
                        .iter()
                        .filter(|a| matches!(a, Action::SelectCard { .. }))
                        .count(),
                    r.size
                );
                points.push(("partner".into(), payment));
            } else {
                assert_eq!(
                    actions(&mut payment)
                        .iter()
                        .filter(|a| matches!(a, Action::ActivateAbility { .. }))
                        .count(),
                    r.size + 1
                );
                points.push(("payment".into(), payment));
            }
        }
        SERPENT | CHAMPION => {
            points.push(("priority".into(), root.fork().unwrap()));
            let mut x = follow(root, &[("cast", 0)]);
            assert_eq!(
                actions(&mut x).len(),
                r.size - if r.state == SERPENT { 6 } else { 4 } + 1
            );
            points.push(("auto-x".into(), x));
            env.fixture_game_mut().mana_payment[0] = ManaPayment::Manual;
            let manual = follow(&env, &[("cast", 0)]);
            let mut payment = follow(&manual, &[("choice", 1)]);
            assert!(actions(&mut payment)
                .iter()
                .any(|a| matches!(a, Action::TapForMana { .. })));
            points.push(("manual-x".into(), manual));
            points.push(("payment".into(), payment));
        }
        DRAGON | TROOPER => {
            for _ in 0..2 {
                env = settle(follow(&env, &[("activate", 0)]));
            }
            let resolution = before_resolution(follow(&env, &[("activate", 0)]), false);
            points.push(("activate".into(), env));
            points.push(("resolution".into(), resolution));
        }
        PROXY => {
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut targets = follow(&resolution, &[("resolve", 0)]);
            assert_eq!(
                targets.action_space_kind(),
                Some(ActionSpaceKind::ChooseTarget)
            );
            assert_eq!(actions(&mut targets).len(), r.size);
            let copy = before_resolution(follow(&targets, &[("choice", 0)]), false);
            points.push(("resolution-entry".into(), resolution));
            points.push(("targets".into(), targets));
            points.push(("resolution-trigger".into(), copy));
        }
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
