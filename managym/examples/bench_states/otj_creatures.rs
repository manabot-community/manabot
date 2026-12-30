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
    for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
        let kind = match state.objects[p.object.slot()].name.as_str() {
            "Gray Ogre" | "Wind Drake" | "Boggart Brute" => CounterKind::PlusOnePlusOne,
            "Prophetic Prism" => CounterKind::Charge,
            s if WALKERS.contains(&s) => CounterKind::Loyalty,
            _ => continue,
        };
        p.change_counters(kind, i as i32 + 1);
    }
    match r.state.as_str() {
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

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut points = vec![("priority".into(), root.fork().unwrap())];
    let mut record = |label: &str, e: &Env| points.push((label.into(), e.fork().unwrap()));
    match r.state.as_str() {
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
        "otj-calamity" | "otj-felidar" => {
            let mut e = follow(root, &[("activate", 0)]);
            record("saddle", &e);
            let calamity = r.state == "otj-calamity";
            for _ in 0..if calamity { r.size } else { 1 } {
                pick(&mut e);
            }
            if e.action_space_kind() == Some(Kind::LookAndSelect) {
                choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
            }
            let mut ready = settle(e);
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
