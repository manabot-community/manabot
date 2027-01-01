use super::{
    advance_to, combat, follow, until, ActionSpaceKind, CounterKind, Env, PlayerId, Recipe, Seat,
    State, StepKind, ZoneType,
};
use managym::{
    flow::trigger::ExileLink,
    state::{ability::AbilitySet, mana::Mana, player::ManaPayment},
};

pub(super) const STATES: &[State] = &[
    State::new("ocelot-copies", "Blessed Ocelot Pride copies N Cats at end step"),
    State::new("nadu-targets", "Giant Growth targets one of N distinct Ogres beside Nadu"),
    State::new("cauldron-grants", "Four exiled Shivan Dragons grant firebreathing to N creatures with counters"),
    State::new("glorybringer-exert", "Declare attacks with N Glorybringers"),
    State::new("laelia-cascade", "Volcanic Torrent cascades through N cards beside Laelia"),
    State::new("laelia-batch", "Rest in Peace exiles N graveyard cards beside Laelia"),
    State::new("goyf-entry", "Pyrogoyf enters beside Barrowgoyf with N cards across graveyards"),
    State::new("storyteller-tokens", "Seasoned Pyromancer discards two spells beside N Staffs, Titania and Third Path Iconoclast"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    let spell = match name {
        "ocelot-copies" => {
            a.add("Ocelot Pride", 1);
            a.add("Plains", 6);
            a.tokens = vec!["token.cat_1_1_w".into(); n];
            return;
        }
        "nadu-targets" => {
            a.add("Nadu, Winged Wisdom", 1);
            a.add("Gray Ogre", n);
            "Giant Growth"
        }
        "cauldron-grants" => {
            a.add("Agatha's Soul Cauldron", 1);
            a.add("Gray Ogre", n);
            a.graveyard = vec!["Shivan Dragon".into(); 4];
            return;
        }
        "glorybringer-exert" => return a.add("Glorybringer", n),
        "laelia-cascade" => {
            a.add("Laelia, the Blade Reforged", 1);
            a.library_top.push("Hill Giant".into());
            a.library_top.extend(vec!["Forest".into(); n - 1]);
            "Volcanic Torrent"
        }
        "laelia-batch" => {
            a.add("Laelia, the Blade Reforged", 1);
            a.graveyard = vec!["Gray Ogre".into(); n];
            "Rest in Peace"
        }
        "goyf-entry" => {
            a.add("Barrowgoyf", 1);
            a.graveyard = vec!["Forest".into(); n / 2];
            b.graveyard = vec!["Gray Ogre".into(); n - n / 2];
            "Pyrogoyf"
        }
        "storyteller-tokens" => {
            a.add("Staff of the Storyteller", n);
            a.add("Titania, Protector of Argoth", 1);
            a.add("Third Path Iconoclast", 1);
            a.hand = vec!["Hill Giant".into(); 2];
            "Seasoned Pyromancer"
        }
        _ => unreachable!(),
    };
    a.hand.insert(0, spell.into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "ocelot-copies" => {
            g.state.turn.history[0].life_gained = 1;
            return;
        }
        "cauldron-grants" => {
            let source = g.state.zones.battlefield_objects(PlayerId(0))[0];
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            for card in g
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec()
            {
                let exiled_object = g.move_object(card, ZoneType::Exile);
                let turn = g.state.turn.turn_number;
                g.state.exile_links.push(ExileLink {
                    source,
                    ability_set,
                    exiled_object,
                    turn,
                    returns: managym::flow::trigger::ExileReturn::Never,
                });
            }
            for p in g.state.permanents.iter_mut().flatten() {
                if p.object != source && p.controller == PlayerId(0) {
                    p.change_counters(CounterKind::PlusOnePlusOne, 1);
                }
            }
            "U"
        }
        "nadu-targets" => {
            for (i, p) in g
                .state
                .permanents
                .iter_mut()
                .flatten()
                .enumerate()
                .take(r.size + 1)
            {
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
            }
            "G"
        }
        "glorybringer-exert" => return,
        "laelia-cascade" => "4R",
        "laelia-batch" => "1W",
        "goyf-entry" => "3R",
        "storyteller-tokens" => "1RR",
        _ => unreachable!(),
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = vec![("priority".into(), root.fork().unwrap())];
    match r.state.as_str() {
        "cauldron-grants" => {}
        "glorybringer-exert" => rows.push(("attack".into(), combat(root, false).unwrap())),
        "nadu-targets" => rows.push((
            "targets".into(),
            advance_to(follow(root, &[("cast", 0)]), ActionSpaceKind::ChooseTarget),
        )),
        name => {
            let end = name == "ocelot-copies";
            let mut env = if end {
                root.fork().unwrap()
            } else {
                follow(root, &[("cast", 0)])
            };
            for label in ["resolution-entry", "resolution"] {
                if label == "resolution-entry"
                    && !matches!(name, "storyteller-tokens" | "laelia-batch")
                {
                    continue;
                }
                env = until(env, label, |e| {
                    let g = e.fixture_game_mut();
                    (!end || g.state.turn.current_step_kind() == StepKind::End)
                        && !g.state.stack_objects.is_empty()
                        && g.state.priority.consecutive_passes == 1
                        && e.action_space_kind() == Some(ActionSpaceKind::Priority)
                });
                rows.push((label.into(), env.fork().unwrap()));
                if label == "resolution-entry" {
                    env = follow(&env, &[("resolve", 0)]);
                }
            }
        }
    }
    rows
}
