use super::{
    actions, before_resolution, follow,
    msh::{choose, permanent},
    settle,
    spg::untap,
    until, Action, Env, PlayerId, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, player::ManaPayment};

pub(super) const STATES: &[State] = &[
    State::new("woe-sharae", "Ultimecia taps N opposing creatures beside Sharae"),
    State::new("woe-rowan-reductions", "Seven spells including Exsanguinate after N Rowan reductions"),
    State::new("woe-specter", "Specter selects one of N graveyard creatures and shrinks N Ogres"),
    State::new("woe-chitterlord", "Ogre Chitterlord enters beside N Rats and pumps the team"),
    State::new("woe-splashy", "Splashy replaces a Sorcerer Role among N Rats beside Keepguard, Savior and a graveyard Vanguard"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    let spell = match name {
        "woe-sharae" => {
            a.add("Sharae of Numbing Depths", 1);
            b.add("Gray Ogre", n);
            "Ultimecia, Temporal Threat"
        }
        "woe-rowan-reductions" => {
            a.add("Rowan, Scion of War", 1);
            a.hand = [
                "Exsanguinate",
                "Hill Giant",
                "Gray Ogre",
                "Shock",
                "Specter of Mortality",
                "Ogre Chitterlord",
                "Lightning Bolt",
            ]
            .map(String::from)
            .into();
            return;
        }
        "woe-specter" => {
            a.graveyard = super::hob::distinct_cards(n, |card| {
                card.types.is_creature() && card.inset.is_none()
            });
            b.add("Gray Ogre", n);
            "Specter of Mortality"
        }
        "woe-chitterlord" => {
            a.cycle(&["token.rat"], n);
            "Ogre Chitterlord"
        }
        "woe-splashy" => {
            a.cycle(&["token.rat"], n);
            for card in [
                "Splashy Spellcaster",
                "Slumbering Keepguard",
                "Savior of the Sleeping",
            ] {
                a.add(card, 1);
            }
            a.graveyard.push("Redtooth Vanguard".into());
            "Crash Through"
        }
        _ => unreachable!(),
    };
    a.hand.push(spell.into());
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let mana = match r.state.as_str() {
        "woe-sharae" => "4UU",
        "woe-rowan-reductions" => {
            e.fixture_game_mut().state.turn.history[0].life_lost = 1;
            "5BBRR"
        }
        "woe-specter" => "3BB",
        "woe-chitterlord" => "4RR",
        "woe-splashy" => {
            let host = permanent(e, "Rat Token");
            e.fixture_game_mut()
                .create_token_attached("token.sorcerer_role", PlayerId(0), host)
                .unwrap();
            // Only the replacement Role should trigger the enchantment listeners.
            e.fixture_game_mut().state.pending_triggers.clear();
            "R"
        }
        _ => unreachable!(),
    };
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    if r.state == "woe-rowan-reductions" {
        for _ in 1..r.size {
            e = untap(settle(follow(&e, &[("activate", 0)])));
        }
        let last = before_resolution(follow(&e, &[("activate", 0)]), false);
        return vec![
            ("priority".into(), follow(&last, &[("resolve", 0)])),
            ("resolution".into(), last),
        ];
    }
    e = follow(&e, &[("cast", 0)]);
    if r.state == "woe-splashy" {
        let host = permanent(&mut e, "Rat Token");
        choose(
            &mut e,
            |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == host),
        );
        let role = until(e, "Splashy trigger", |e| {
            let g = e.fixture_game_mut();
            g.state.stack_objects.len() == 2 && g.state.priority.consecutive_passes == 1
        });
        return vec![("resolution".into(), role)];
    }
    let spell = before_resolution(e, false);
    let trigger = before_resolution(follow(&spell, &[("resolve", 0)]), false);
    if r.state == "woe-specter" {
        let mut picks = follow(&trigger, &[("resolve", 0)]);
        assert_eq!(
            actions(&mut picks)
                .iter()
                .filter(|a| matches!(a, Action::SelectCard { .. }))
                .count(),
            r.size
        );
        let mut one = picks.fork().unwrap();
        choose(&mut one, |a| matches!(a, Action::SelectCard { .. }));
        if actions(&mut one)
            .iter()
            .any(|a| matches!(a, Action::Decline { .. }))
        {
            choose(&mut one, |a| matches!(a, Action::Decline { .. }));
        }
        return vec![
            ("first".into(), picks),
            ("resolution".into(), before_resolution(one, false)),
        ];
    }
    vec![("resolution".into(), trigger)]
}
