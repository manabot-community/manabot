use super::{
    actions, before_resolution, follow, msh::choose, msh_connive::cast, settle, Action,
    ActionSpaceKind, Env, PlayerId, Recipe, Seat, State, Target, ZoneType,
};
use managym::state::player::ManaPayment;

const TOP: &str = "bro_over_the_top";
const COPY: &str = "bro_over_the_top_clone";
const MISHRA: &str = "bro_mishras_command";
const REMORSE: &str = "bro_overwhelming_remorse";
const TITANIA: &str = "bro_titanias_command";
const SEARCH: &str = "bro_titanias_command_search";
const KROOG: &str = "bro_fall_of_kroog";
const SHELL: &str = "bro_unleash_shell";
const URZA: &str = "bro_urzas_command";
const SOUL: &str = "bro_soul_partition";

pub(super) const STATES: &[State] = &[
    State::new(
        TOP,
        "Over the Top reveals N cards per seat, including a sorcery",
    ),
    State::new(
        COPY,
        "Over the Top reveals a Clone beside simultaneous entries",
    ),
    State::new(
        MISHRA,
        "Mishra's Command targets a player with N cards and a creature at X=N",
    ),
    State::new(
        REMORSE,
        "Overwhelming Remorse with N dead creatures and N targets",
    ),
    State::new(
        TITANIA,
        "Titania's Command exiles N cards and puts counters on N creatures",
    ),
    State::new(
        SEARCH,
        "Titania's Command searches N extra lands before team counters",
    ),
    State::new(KROOG, "The Fall of Kroog against N lands and N creatures"),
    State::new(SHELL, "Unleash Shell against N lands and N creatures"),
    State::new(
        URZA,
        "Urza's Command shrinks N creatures and makes a Construct beside N artifacts",
    ),
    State::new(
        SOUL,
        "N opposing Spectral Sailors castable from exile through Soul Partition",
    ),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    // Keep the resolving pass visible even when the caster taps out.
    if name != SOUL {
        b.add("Mountain", 1);
        b.hand.push("Lightning Bolt".into());
    }
    let (spell, land, cost) = match name {
        TOP | COPY => {
            for seat in [&mut *a, &mut *b] {
                seat.add("Gray Ogre", n);
                seat.library_top = vec!["Hill Giant".into(); n];
            }
            a.library_top[0] = if name == COPY { "Clone" } else { "Divination" }.into();
            ("Over the Top", "Mountain", 7)
        }
        MISHRA | REMORSE => {
            b.battlefield.extend(super::hob::vanilla_creatures(n - 1));
            b.entered.push("Chandra, Torch of Defiance".into());
            if name == MISHRA {
                a.hand = super::hob::vanilla_creatures(n);
                ("Mishra's Command", "Mountain", n + 1)
            } else {
                a.graveyard = vec!["Hill Giant".into(); n];
                ("Overwhelming Remorse", "Swamp", 1)
            }
        }
        TITANIA | SEARCH => {
            a.add("Gray Ogre", n);
            if name == SEARCH {
                a.library_top = vec!["Forest".into(); n];
            } else {
                b.graveyard = vec!["Hill Giant".into(); n];
            }
            ("Titania's Command", "Forest", 6)
        }
        KROOG | SHELL => {
            super::trk_fourth::add_distinct_lands(b, n - 1);
            b.battlefield.extend(super::hob::vanilla_creatures(n));
            if name == KROOG {
                ("The Fall of Kroog", "Mountain", 6)
            } else {
                ("Unleash Shell", "Mountain", 5)
            }
        }
        URZA => {
            a.add("Juggernaut", n);
            b.add("Gray Ogre", n);
            ("Urza's Command", "Island", 4)
        }
        SOUL => {
            b.add("Spectral Sailor", n);
            b.add("Island", 3);
            a.hand = vec!["Soul Partition".into(); n];
            a.add("Plains", 2 * n);
            a.hand.push("Lightning Bolt".into());
            a.add("Mountain", 1);
            return;
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
    a.add(land, cost);
}

pub(super) fn prepare(_: &Recipe, env: &mut Env) {
    env.fixture_game_mut().mana_payment = [ManaPayment::Auto; 2];
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut env = root.fork().unwrap();
    let mut points = vec![];
    let name = r.state.as_str();
    if name == SOUL {
        for _ in 0..r.size {
            cast(&mut env, "Soul Partition");
            // Every legal target is a Sailor. Equivalent copies can auto-select.
            env = settle(env);
        }
        let mut reply = follow(&env, &[("resolve", 0)]);
        assert_eq!(
            reply
                .fixture_game_mut()
                .state
                .zones
                .zone_objects(ZoneType::Exile, PlayerId(1))
                .len(),
            r.size
        );
        assert!(actions(&mut reply).iter().any(|a| matches!(
            a,
            Action::CastSpell {
                player: PlayerId(1),
                ..
            }
        )));
        return vec![("priority".into(), reply)];
    }
    points.push(("priority".into(), root.fork().unwrap()));
    cast(&mut env, &r.seats[0].hand[0]);
    let modes: &[usize] = match name {
        MISHRA => &[r.size, 0, 1],
        TITANIA => &[0, 3],
        SEARCH => &[1, 3],
        URZA => &[0, 2],
        _ => &[],
    };
    for &wanted in modes {
        choose(
            &mut env,
            |a| matches!(a,Action::ChooseMode{mode,..} if *mode==wanted),
        );
    }
    if matches!(name, MISHRA | TITANIA) {
        let player = PlayerId(usize::from(name != MISHRA));
        points.push(("player".into(), env.fork().unwrap()));
        choose(
            &mut env,
            |a| matches!(a,Action::ChooseTarget{target:Target::Player(id),..} if *id==player),
        );
    }
    if matches!(name, MISHRA | REMORSE | KROOG | SHELL) {
        assert_eq!(env.action_space_kind(), Some(ActionSpaceKind::ChooseTarget));
        points.push(("targets".into(), env.fork().unwrap()));
    }
    let resolution = before_resolution(env, false);
    if matches!(name, COPY | MISHRA | SEARCH | URZA) {
        let after = follow(&resolution, &[("resolve", 0)]);
        let label = match name {
            COPY => {
                assert_eq!(
                    after.action_space_kind(),
                    Some(ActionSpaceKind::ChooseTarget)
                );
                "entry-choice"
            }
            MISHRA => "discard",
            SEARCH => "search",
            _ => "construct",
        };
        points.push((label.into(), after));
    }
    points.push(("resolution".into(), resolution));
    points
}
