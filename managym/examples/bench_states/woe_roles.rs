use super::{
    actions, before_resolution, follow,
    hob::distinct_cards,
    msh::{choose, permanent},
    settle, spg, Action, AttachmentTarget, CounterKind, Env, Recipe, Seat, State, Target,
};
use managym::state::{mana::Mana, permanent::ValueChoice, player::ManaPayment};
use std::sync::Arc;

pub(super) const STATES: &[State] = &[
    State::new("woe-sewer", "Twisted Sewer-Witch doubles Roles on N Rats beside three token and graveyard watchers"),
    State::new("woe-yenna", "Yenna copies Pacifism among N unique enchantments with N opposing hosts"),
    State::new("woe-will", "N resolved Will discounts for N copies of Divination"),
    State::new("woe-talion", "Gray Ogre matches N opposing Talions by power and toughness"),
    State::new("woe-colony", "Chandra's Ignition deals N+2 damage to Tangled Colony and N Giants before doubled Rat creation"),
];

const TALION: &str = "Talion, the Kindly Lord";

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    match name {
        "woe-sewer" => {
            a.add("Typhoid Rats", n);
            for card in [
                "Doubling Season",
                "Warehouse Tabby",
                "Wicked Visitor",
                "Wildwood Mentor",
            ] {
                a.add(card, 1);
            }
            a.hand.push("Twisted Sewer-Witch".into());
        }
        "woe-yenna" => {
            a.add("Yenna, Redtooth Regent", 1);
            a.add("Pacifism", 1);
            a.battlefield.extend(distinct_cards(n - 1, |c| {
                c.types.is_enchantment()
                    && c.subtypes.is_empty()
                    && c.supertypes.is_empty()
                    && c.statics.is_empty()
                    && c.activated_abilities.is_empty()
                    && c.replacement_effects.is_empty()
            }));
            b.add("Gray Ogre", n);
        }
        "woe-will" => {
            a.add("Will, Scion of Peace", 1);
            a.hand.extend(vec!["Divination".into(); n]);
        }
        "woe-talion" => {
            b.add("Sakashima of a Thousand Faces", 1);
            b.add(TALION, n);
            a.hand.push("Gray Ogre".into());
        }
        "woe-colony" => {
            a.add("Gray Ogre", 1);
            a.add("Tangled Colony", 1);
            a.add("Doubling Season", 1);
            b.add("Hill Giant", n);
            a.hand.push("Chandra's Ignition".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, e: &mut Env) {
    let mana = match r.state.as_str() {
        "woe-sewer" => "3BB",
        "woe-yenna" => {
            let aura = permanent(e, "Pacifism");
            let host = permanent(e, "Gray Ogre");
            let state = &mut e.fixture_game_mut().state;
            let target = state
                .live(state.permanents[host].as_ref().unwrap().object)
                .unwrap();
            state.permanents[aura].as_mut().unwrap().attached_to =
                Some(AttachmentTarget::Permanent(target));
            "2"
        }
        "woe-will" => {
            e.fixture_game_mut().state.turn.history[0].life_gained = 1;
            if r.size == 1 {
                "1U"
            } else {
                "U"
            }
        }
        "woe-talion" => {
            let state = &mut *e.fixture_game_mut().state;
            for permanent in state.permanents.iter_mut().flatten() {
                if state.objects[permanent.object.slot()].name == TALION {
                    permanent.chosen = Some(Arc::new(ValueChoice::Number(2)));
                }
            }
            "2R"
        }
        "woe-colony" => {
            let host = permanent(e, "Gray Ogre");
            e.fixture_game_mut().state.permanents[host]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, r.size as i32);
            "3RR"
        }
        _ => unreachable!(),
    };
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = Vec::new();
    match r.state.as_str() {
        "woe-will" => {
            for _ in 0..r.size {
                e = spg::untap(settle(follow(&e, &[("activate", 0)])));
            }
            assert!(actions(&mut e)
                .iter()
                .any(|a| matches!(a, Action::CastSpell { .. })));
            points.push(("priority".into(), e));
        }
        "woe-talion" => points.push(("priority".into(), e)),
        "woe-yenna" => {
            let aura = permanent(&mut e, "Pacifism");
            let mut target = follow(&e, &[("activate", 0)]);
            if r.size > 1 {
                choose(
                    &mut target,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == aura),
                );
            }
            points.push(("priority".into(), e));
            points.push(("resolution".into(), before_resolution(target, false)));
        }
        "woe-sewer" | "woe-colony" => {
            let mut spell = follow(&e, &[("cast", 0)]);
            if r.state == "woe-colony" {
                let host = permanent(&mut spell, "Gray Ogre");
                choose(
                    &mut spell,
                    |a| matches!(a, Action::ChooseTarget { target: Target::Permanent(id), .. } if *id == host),
                );
            }
            let pass = before_resolution(spell, false);
            let trigger = before_resolution(follow(&pass, &[("resolve", 0)]), false);
            let mut result = follow(&trigger, &[("resolve", 0)]);
            let state = &result.fixture_game_mut().state;
            let (name, count) = if r.state == "woe-colony" {
                ("Rat Token", 2 * (r.size + 2))
            } else {
                ("Wicked", r.size + 2)
            };
            assert_eq!(
                state
                    .permanents
                    .iter()
                    .flatten()
                    .filter(|p| state[p.object].name == name)
                    .count(),
                count,
                "{name}"
            );
            if r.state == "woe-colony" {
                points.push(("damage".into(), pass));
            }
            points.push(("resolution-trigger".into(), trigger));
            points.push(("after".into(), result));
        }
        _ => unreachable!(),
    }
    points
}
