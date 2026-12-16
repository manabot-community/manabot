#![allow(dead_code)]
use managym::{agent::{action::{Action,ActionSpaceKind},env::Env}, flow::turn::StepKind, state::{game_object::{PlayerId,PermanentId},permanent::CounterKind,player::{GameSetup,ManaFloats,PlayerConfig},zone::ZoneType}};
use std::collections::BTreeMap;
struct State {
    name: &'static str,
    description: &'static str,
    sizes: &'static [usize],
}

impl State {
    const fn new(name: &'static str, description: &'static str) -> Self {
        Self::sized(name, description, &[4, 8, 16])
    }

    const fn sized(name: &'static str, description: &'static str, sizes: &'static [usize]) -> Self {
        Self {
            name,
            description,
            sizes,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Seat {
    battlefield: Vec<String>,
    hand: Vec<String>,
    graveyard: Vec<String>,
    sideboard: Vec<String>,
    tokens: Vec<String>,
    /// Library cards manifested face down after the named permanents enter.
    manifests: usize,
    /// Moved from hand to the battlefield through the zone move, so entry
    /// replacements ("enters prepared") apply.
    entered: Vec<String>,
    /// Stacked on top of the library in this order, last card drawn first.
    library_top: Vec<String>,
}
impl Seat {
    fn add(&mut self, name: &str, count: usize) {
        self.battlefield
            .extend(std::iter::repeat_n(name.to_string(), count));
    }
}
#[derive(Clone, Debug)]
struct Recipe {
    state: String,
    size: usize,
    seats: [Seat; 2],
}
fn build(recipe: &Recipe) -> Env {
    let players: Vec<_> = recipe
        .seats
        .iter()
        .enumerate()
        .map(|(i, seat)| {
            let mut deck = if recipe.state == "companion-setup" {
                BTreeMap::new()
            } else {
                BTreeMap::from([("Plains".into(), 24)])
            };
            for name in seat
                .battlefield
                .iter()
                .chain(&seat.hand)
                .chain(&seat.graveyard)
                .chain(&seat.entered)
                .chain(&seat.library_top)
            {
                *deck.entry(name.clone()).or_default() += 1;
            }
            let mut sideboard = BTreeMap::new();
            for name in &seat.sideboard {
                *sideboard.entry(name.clone()).or_default() += 1;
            }
            PlayerConfig::new(format!("seat {i}"), deck).with_sideboard(sideboard)
        })
        .collect();
    let mut setup = GameSetup::from(players);
    if matches!(
        recipe.state.as_str(),
        "bolgs-company-goblin-payment"
            | "vivi-high-power-payment"
            | "float-origins"
            | "shang-chi-haste-mana"
            | "baxter-building-combo"
            | "mixed-pools"
            | "paradise-druid-taps"
            | "paradise-druid-control"
            | "ether-mana-search"
            | "fca-mana"
            | "fca-mana-control"
            | "fca-mana-copies"
    ) {
        setup.mana_floats[0] = ManaFloats::All;
    }
    let mut env = Env::new(7, true, false);
    env.reset(setup).unwrap();
    if recipe.state == "companion-setup" {
        return env;
    }
    if matches!(
        recipe.state.as_str(),
        "living-wish" | "cunning-wish" | "granted-wish"
    ) {
        msh::choose(&mut env, |a| matches!(a, Action::SelectCard { .. }));
    }
    for _ in 0..2 {
        let keep = actions(&mut env)
            .iter()
            .position(|action| matches!(action, Action::ChooseMode { mode: 0, .. }))
            .expect("opening hand offers keep");
        env.step(keep as i64).unwrap();
    }
    if matches!(
        recipe.state.as_str(),
        "guildpact-lands" | "chancellor-swarm"
    ) && env.action_space_kind() == Some(ActionSpaceKind::LookAndSelect)
    {
        msh::choose(&mut env, |a| matches!(a, Action::Decline { .. }));
    }
    for (i, seat) in recipe.seats.iter().enumerate() {
        env.scenario_clear_hand(i).unwrap();
        for name in &seat.battlefield {
            env.scenario_force_battlefield(i, name, true).unwrap();
        }
        for name in &seat.hand {
            env.scenario_force_card_in_hand(i, name).unwrap();
        }
        for name in &seat.graveyard {
            env.scenario_force_card_in_hand(i, name).unwrap();
            let game = env.fixture_game_mut();
            let card = *game
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(i))
                .last()
                .unwrap();
            let state = &mut *game.state;
            state
                .zones
                .move_object(&state.objects, card, PlayerId(i), ZoneType::Graveyard);
        }
        for name in &seat.entered {
            env.scenario_force_card_in_hand(i, name).unwrap();
            let game = env.fixture_game_mut();
            let card = *game
                .state
                .zones
                .zone_objects(ZoneType::Hand, PlayerId(i))
                .last()
                .unwrap();
            game.move_object(card, ZoneType::Battlefield);
        }
        if !seat.library_top.is_empty() {
            // Remove every named copy before stacking, so repeated names stay distinct.
            for name in &seat.library_top {
                env.scenario_force_card_in_hand(i, name).unwrap();
            }
            let game = env.fixture_game_mut();
            let player = PlayerId(i);
            let hand = game.state.zones.zone_objects(ZoneType::Hand, player);
            let top: Vec<_> = hand
                .iter()
                .skip(hand.len() - seat.library_top.len())
                .copied()
                .collect();
            for card in top {
                game.state.place_object(card, player, ZoneType::Library);
            }
        }
    }
    standard_staples::prepare(recipe, &mut env);
    env.scenario_refresh().unwrap();
    env
}
fn actions(env: &mut Env) -> Vec<Action> {
    env.fixture_game_mut()
        .action_space()
        .unwrap()
        .actions
        .clone()
}
fn first_action(env: &mut Env, kind: &str) -> Option<usize> {
    nth_action(env, kind, 0)
}
fn nth_action(env: &mut Env, kind: &str, nth: usize) -> Option<usize> {
    let offered = actions(env);
    let matching = offered.iter().enumerate().filter(|(_, a)| match kind {
        "cast" => matches!(a, Action::CastSpell { .. }),
        "adventure" => matches!(
            a,
            Action::CastSpell {
                profile: managym::state::card::SpellProfile::Adventure,
                ..
            }
        ),
        "land" => matches!(a, Action::PlayLand { .. }),
        "activate" => matches!(
            a,
            Action::ActivateAbility { .. } | Action::ActivateCardAbility { .. }
        ),
        "attack" => matches!(
            a,
            Action::DeclareAttacker {
                attack: Some(_),
                ..
            }
        ),
        "block" => matches!(
            a,
            Action::DeclareBlocker {
                attacker: Some(_),
                ..
            }
        ),
        "damage" | "resolve" => matches!(a, Action::PassPriority { .. }),
        "choice" => !matches!(
            a,
            Action::PassPriority { .. }
                | Action::CastSpell { .. }
                | Action::PlayLand { .. }
                | Action::ActivateAbility { .. }
                | Action::ActivateCardAbility { .. }
                | Action::DeclareAttacker { .. }
                | Action::DeclareBlocker { .. }
        ),
        _ => false,
    });
    matching.map(|(index, _)| index).nth(nth)
}
/// The decision a cost choice is made at: each step of `path` takes the nth
/// offered action of a kind. Fixture preparation only.
fn follow(root: &Env, path: &[(&str, usize)]) -> Env {
    let mut env = root.fork().unwrap();
    for &(kind, nth) in path {
        let index = nth_action(&mut env, kind, nth)
            .unwrap_or_else(|| panic!("no {kind} action {nth} on the way to a cost choice"));
        env.step(index as i64).unwrap();
    }
    env
}
fn before_resolution(mut env: Env, after_first: bool) -> Env {
    let turn = env.fixture_game_mut().state.turn.turn_number;
    for _ in 0..32 {
        let game = env.fixture_game_mut();
        assert_eq!(game.state.turn.turn_number, turn, "missed resolution");
        let ready = game.state.stack_objects.len() == 1
            && game.state.priority.consecutive_passes == 1
            && (!after_first
                || game
                    .state
                    .turn
                    .ability_resolutions_this_turn
                    .iter()
                    .any(|(_, n)| n == 1));
        if ready && env.action_space_kind() == Some(ActionSpaceKind::Priority) {
            return env;
        }
        let next = first_action(&mut env, "resolve").unwrap_or(0);
        env.step(next as i64).unwrap();
    }
    panic!("never reached the final resolution pass");
}

// Only pass priority or take the first continuation on this turn. Stop at a
// witnessed decision so trivial skipping cannot silently move the benchmark.
fn advance_to(mut env: Env, kind: ActionSpaceKind) -> Env {
    let turn = env.fixture_game_mut().state.turn.turn_number;
    for _ in 0..256 {
        assert!(!env.is_game_over() && env.fixture_game_mut().state.turn.turn_number == turn);
        if env.action_space_kind() == Some(kind) {
            return env;
        }
        let next = first_action(&mut env, "resolve").unwrap_or(0);
        env.step(next as i64).unwrap();
    }
    panic!("missed the {kind:?} checkpoint");
}

/// Resolve the stack, taking the first offer of each choice, until priority
/// returns with nothing on it.
fn settle(mut env: Env) -> Env {
    for _ in 0..256 {
        if env.action_space_kind() == Some(ActionSpaceKind::Priority)
            && env.fixture_game_mut().state.stack_objects.is_empty()
        {
            return env;
        }
        let next = first_action(&mut env, "resolve").unwrap_or(0);
        env.step(next as i64).unwrap();
    }
    panic!("fixture never settled");
}

// Pass both seats through turn boundaries, declining combat with other creatures.
fn until(mut env: Env, label: &str, ready: impl Fn(&mut Env) -> bool) -> Env {
    for _ in 0..1024 {
        if ready(&mut env) {
            return env;
        }
        let index = actions(&mut env)
            .iter()
            .position(|a| {
                matches!(
                    a,
                    Action::PassPriority { .. }
                        | Action::DeclareAttacker { attack: None, .. }
                        | Action::DeclareBlocker { attacker: None, .. }
                )
            })
            .unwrap_or(0);
        env.step(index as i64).unwrap();
        assert!(!env.is_game_over(), "game ended before {label}");
    }
    panic!("missed {label}")
}
mod msh {use super::*;
pub(super) fn permanent(env: &mut Env, name: &str) -> PermanentId {
    let game = env.fixture_game_mut();
    game.state
        .permanents
        .iter()
        .flatten()
        .find(|p| game.state[p.object].name == name)
        .and_then(|p| game.state.permanent_of(p.object))
        .unwrap()
}
pub(super) fn choose(env: &mut Env, predicate: impl Fn(&Action) -> bool) {
    let offered = actions(env);
    let index = offered
        .iter()
        .position(predicate)
        .unwrap_or_else(|| panic!("unexpected offers {offered:?}"));
    env.step(index as i64).unwrap();
}
} mod msh_connive {use super::*;use super::msh::choose;
pub(super) fn cast(env: &mut Env, name: &str) {
    let game = env.fixture_game_mut();
    let spell = *game
        .state
        .zones
        .zone_objects(ZoneType::Hand, PlayerId(0))
        .iter()
        .find(|&&id| game.state[id].name == name)
        .unwrap();
    choose(
        env,
        |a| matches!(a, Action::CastSpell { object, .. } if *object == spell),
    );
}
} mod crucible {use super::*;
pub(super) fn last_pass(env: Env, depth: usize) -> Env {
    until(env, "resolution pass", |e| {
        let g = e.fixture_game_mut();
        g.state.stack_objects.len() == depth
            && g.state.priority.consecutive_passes == 1
            && e.action_space_kind() == Some(ActionSpaceKind::Priority)
    })
}
} mod standard_staples {
use super::{
    actions, before_resolution,
    crucible::last_pass,
    follow,
    msh::{choose, permanent},
    msh_connive::cast,
    settle, until, Action, ActionSpaceKind, CounterKind, Env, Recipe, Seat, State, StepKind,
};
use managym::state::{mana::Mana, player::ManaPayment, stack_object::StackObject};

const RAL: &str = "Ral, Crackling Wit";
const AMALIA: &str = "Amalia Benavides Aguirre";
const OVERLORD: &str = "Overlord of the Balemurk";

pub(super) const STATES: &[State] = &[
    State::new("ral-storm", "Opt after N Raging Goblins with one Ral emblem"),
    State::new("ral-double-storm", "Opt after N Raging Goblins with two Ral emblems"),
    State::new("amalia-explore", "A creature enters under Case of the Uneaten Feast, Amalia and N Starscape Clerics. Explore reaches power 20"),
    State::new("lively-dirge", "Lively Dirge returns up to two of N creatures with a total mana value of at most four"),
    State::new("impending-overlords", "N Overlords of the Balemurk cast for impending each go from five time counters to four at end of turn. Spending the last response on Lightning Bolt lets trivial skipping run all N resolutions"),
];

pub(super) fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    match name {
        "ral-storm" | "ral-double-storm" => {
            a.graveyard.push(RAL.into());
            a.hand
                .extend(std::iter::repeat_n("Raging Goblin".into(), n));
            a.hand.push("Opt".into());
            a.library_top
                .extend(std::iter::repeat_n("Plains".into(), n));
        }
        "amalia-explore" => {
            a.add("Case of the Uneaten Feast", 1);
            a.add("Starscape Cleric", n);
            a.add(AMALIA, 1);
            a.hand.push("Savannah Lions".into());
            a.library_top.push("Gray Ogre".into());
        }
        "lively-dirge" => {
            let creatures = [
                "Gray Ogre",
                "Savannah Lions",
                "Runeclaw Bear",
                "Hill Giant",
                "Wind Drake",
                "Llanowar Elves",
                "Fog Bank",
                "Giant Spider",
                "Goblin Boarders",
                "Raging Goblin",
                "Hungry Ghoul",
                "War Mammoth",
                "Goblin Smuggler",
                "Spectral Sailor",
                "Strix Lookout",
                "Squad Rallier",
            ];
            a.graveyard
                .extend(creatures.into_iter().cycle().take(n).map(String::from));
            a.hand.push("Lively Dirge".into());
        }
        "impending-overlords" => {
            a.hand.extend(std::iter::repeat_n(OVERLORD.into(), n));
            a.library_top
                .extend(std::iter::repeat_n("Plains".into(), 4 * n));
            a.hand.push("Plains".into());
        }
        _ => unreachable!(),
    }
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    let pool = match r.state.as_str() {
        "ral-storm" | "ral-double-storm" => "R".repeat(r.size) + "U",
        "amalia-explore" => {
            let id = permanent(env, AMALIA);
            env.fixture_game_mut().state.permanents[id]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::PlusOnePlusOne, 17);
            "W".into()
        }
        "lively-dirge" => "3B".into(),
        "impending-overlords" => "BB".repeat(r.size),
        _ => unreachable!(),
    };
    let game = env.fixture_game_mut();
    game.mana_payment[0] = ManaPayment::Auto;
    game.state.players[0]
        .mana_pool
        .add(&Mana::parse(&pool), None);
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut e = root.fork().unwrap();
    let mut points = vec![];
    let n = r.size;
    match r.state.as_str() {
        "ral-storm" | "ral-double-storm" => {
            for _ in 0..n {
                cast(&mut e, "Raging Goblin");
                e = settle(e);
            }
            let emblems = if r.state == "ral-storm" { 1 } else { 2 };
            for _ in 0..emblems {
                e.scenario_force_battlefield(0, RAL, true).unwrap();
                let id = permanent(&mut e, RAL);
                let ral = e.fixture_game_mut().state.permanents[id].as_mut().unwrap();
                ral.change_counters(
                    CounterKind::Loyalty,
                    10 - ral.counter_count(CounterKind::Loyalty),
                );
                e.scenario_refresh().unwrap();
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ActivateAbility {
                            ability_index: 2,
                            ..
                        }
                    )
                });
                e = settle(e);
            }
            points.push(("priority".into(), e.fork().unwrap()));
            cast(&mut e, "Opt");
            let trigger = last_pass(e, 1 + emblems);
            let mut copies = follow(&trigger, &[("resolve", 0)]);
            assert_eq!(
                copies.fixture_game_mut().state.stack_objects.len(),
                n + emblems
            );
            points.push(("resolution".into(), trigger));
            // The first wave of Opt copies resolves above the second trigger.
            if emblems == 2 {
                let second = last_pass(copies.fork().unwrap(), 2);
                let mut wave = follow(&second, &[("resolve", 0)]);
                assert_eq!(wave.fixture_game_mut().state.stack_objects.len(), n + 1);
                points.push(("resolution-trigger".into(), second));
            }
            points.push(("copies".into(), copies));
        }
        "amalia-explore" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let gain = before_resolution(follow(&entry, &[("resolve", 0)]), false);
            let order = follow(&gain, &[("resolve", 0)]);
            assert_eq!(
                order.action_space_kind(),
                Some(ActionSpaceKind::OrderTriggers)
            );
            assert_eq!(order.action_count().unwrap(), n + 1);
            let explore = until(order.fork().unwrap(), "Amalia trigger", |e| {
                let state = &e.fixture_game_mut().state;
                state.priority.consecutive_passes == 1
                    && state
                        .stack_objects
                        .last()
                        .and_then(StackObject::source_object)
                        .is_some_and(|id| state[id].name == AMALIA)
            });
            let choice = follow(&explore, &[("resolve", 0)]);
            assert_eq!(
                choice.action_space_kind(),
                Some(ActionSpaceKind::LookAndSelect)
            );
            points.push(("resolution-entry".into(), entry));
            points.push(("resolution-trigger".into(), gain));
            points.push(("order".into(), order));
            points.push(("resolution".into(), explore));
            points.push(("power-20".into(), choice));
        }
        "lively-dirge" => {
            cast(&mut e, "Lively Dirge");
            choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 1, .. }));
            let pass = before_resolution(e, false);
            let mut first = follow(&pass, &[("resolve", 0)]);
            assert_eq!(first.action_count().unwrap(), n + 1);
            points.push(("resolution".into(), pass));
            points.push(("first".into(), first.fork().unwrap()));
            if n > 1 {
                let offered = actions(&mut first);
                let game = first.fixture_game_mut();
                let ogre = offered
                    .iter()
                    .position(|a| match a {
                        Action::SelectCard { object, .. } => {
                            game.state[*object].name == "Gray Ogre"
                        }
                        _ => false,
                    })
                    .unwrap();
                first.step(ogre as i64).unwrap();
                points.push(("second".into(), first));
            }
        }
        "impending-overlords" => {
            for _ in 0..n {
                cast(&mut e, OVERLORD);
                if e.action_space_kind() == Some(ActionSpaceKind::PayOrNot) {
                    choose(&mut e, |a| matches!(a, Action::PayCost { .. }));
                }
                e = settle(e);
            }
            let pass = until(e, "end of postcombat main", |e| {
                let state = &e.fixture_game_mut().state;
                state.turn.current_step_kind() == StepKind::PostcombatMain
                    && state.priority.consecutive_passes == 1
            });
            let order = follow(&pass, &[("resolve", 0)]);
            let trigger = last_pass(order.fork().unwrap(), n);
            let bolt = follow(&trigger, &[("cast", 0)]);
            assert_eq!(
                bolt.action_space_kind(),
                Some(ActionSpaceKind::ChooseTarget)
            );
            points.push(("resolution-entry".into(), pass));
            points.push(("order".into(), order));
            points.push(("resolution".into(), trigger));
            points.push(("last-response".into(), bolt));
        }
        _ => unreachable!(),
    }
    points
}

}
fn main() {
    println!("TrackedState {} bytes",std::mem::size_of::<managym::flow::game::TrackedState>());
    let mut r = Recipe {state:"impending-overlords".into(),size:16,seats:Default::default()};
    standard_staples::seats(&r.state,r.size,&mut r.seats);
    let mut points=standard_staples::checkpoints(&build(&r),&r);
    let (label,mut e)=points.pop().unwrap();
    assert_eq!(label,"last-response");
    let game=e.fixture_game_mut();
    let ids:Vec<_>=game.state.permanents.iter().flatten()
        .filter(|p| p.counter_count(CounterKind::Time)==5)
        .map(|p| game.state.permanent_of(p.object).unwrap()).collect();
    assert_eq!(ids.len(),r.size);
    for &id in &ids { assert_eq!(game.state.change_counters(id,CounterKind::Time,-4),Some(1)); }
    assert!(!game.characteristics(ids[0]).is_creature());
    let index=first_action(&mut e,"choice").unwrap();
    let start=std::time::Instant::now();
    let mut resolved=0;
    for _ in 0..4096 {
        let mut env=e.fork().unwrap();
        env.step(index as i64).unwrap();
        let g=env.fixture_game_mut(); let count=ids.iter()
            .filter(|&&id| g.state.permanents[id].as_ref().unwrap().counter_count(CounterKind::Time)==0 && g.characteristics(id).is_creature()).count();
        assert_eq!(count,r.size);
        resolved+=count;
    }
    println!("{} removals, {} us/step including fork and check",resolved,start.elapsed().as_micros()/4096);
}
