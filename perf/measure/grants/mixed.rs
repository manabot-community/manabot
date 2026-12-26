use managym::{agent::{env::Env,action::{Action,ActionSpaceKind}},
state::{game_object::{PlayerId,PermanentId,Target},permanent::CounterKind,mana::Mana,player::{PlayerConfig,GameSetup,ManaPayment,ManaFloats},zone::ZoneType}};
use std::{collections::BTreeMap,time::Instant};
#[derive(Default)]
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
    /// `size` permanents cycling `names`; a `token.` name is a token key.
    fn cycle(&mut self, names: &[&str], size: usize) {
        for &name in names.iter().cycle().take(size) {
            if name.starts_with("token.") {
                self.tokens.push(name.into());
            } else {
                self.add(name, 1);
            }
        }
    }
}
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
    if recipe.state == "pentad-prisms" {
        setup.mana_floats[0] = ManaFloats::Usable;
    }
    if recipe.state == "relic-lumberjack-auto" {
        setup.mana_payment[0] = managym::state::player::ManaPayment::Auto;
    }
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
    for _ in 0..2 {
        let keep = actions(&mut env)
            .iter()
            .position(|action| matches!(action, Action::ChooseMode { mode: 0, .. }))
            .expect("opening hand offers keep");
        env.step(keep as i64).unwrap();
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
        for (index, token) in seat.tokens.iter().enumerate() {
            let game = env.fixture_game_mut();
            let id = game.create_token(token, PlayerId(i)).unwrap();
            let permanent = game.state.permanents[id].as_mut().unwrap();
            permanent.without_continuous_control = false;
            if matches!(
                recipe.state.as_str(),
                "blood-payment" | "forebear-graveyard" | "food-returns"
            ) {
                // Keep two distinct sacrifice offers despite trivial-decision skipping.
                permanent.tapped = index % 2 == 1;
            }
            if recipe.state == "lathril-elves" {
                permanent.change_counters(CounterKind::PlusOnePlusOne, index as i32);
            }
        }
        for _ in 0..seat.manifests {
            let game = env.fixture_game_mut();
            let top = *game
                .state
                .zones
                .zone_objects(ZoneType::Library, PlayerId(i))
                .last()
                .expect("library card to manifest");
            let manifested = game.manifest(top, PlayerId(i));
            let id = game.lookup_current_permanent(manifested).unwrap();
            game.state.permanents[id]
                .as_mut()
                .unwrap()
                .without_continuous_control = false;
        }
    }
    let g=env.fixture_game_mut();
    g.state.players[0].life=4;
    g.state.players[0].mana_pool.add(&Mana::parse(&"B".repeat(recipe.size+2)),None);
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
fn permanent(env: &mut Env, name: &str) -> PermanentId {
    let game = env.fixture_game_mut();
    game.state
        .permanents
        .iter()
        .flatten()
        .find(|p| game.state[p.object].name == name)
        .and_then(|p| game.state.permanent_of(p.object))
        .unwrap()
}
fn choose(env: &mut Env, predicate: impl Fn(&Action) -> bool) {
    let offered = actions(env);
    let index = offered
        .iter()
        .position(predicate)
        .unwrap_or_else(|| panic!("unexpected offers {offered:?}"));
    env.step(index as i64).unwrap();
}
fn resolution_path(e: &mut Env, first_choice: impl FnOnce(&Env)) -> Vec<i64> {
    let mut path = Vec::new();
    let mut choice = Some(first_choice);
    for _ in 0..1024 {
        let index = if e.action_space_kind() == Some(ActionSpaceKind::Priority) {
            if e.fixture_game_mut().state.stack_objects.is_empty() {
                return path;
            }
            first_action(e, "resolve").unwrap()
        } else {
            if let Some(save) = choice.take() {
                save(e);
            }
            let offered = actions(e);
            // Keep the original storm target and take available land or library picks.
            offered
                .iter()
                .position(|a| matches!(a, Action::SelectCard { .. }))
                .or_else(|| {
                    offered
                        .iter()
                        .position(|a| matches!(a, Action::Decline { .. }))
                })
                .unwrap_or(0)
        };
        path.push(index as i64);
        e.step(index as i64).unwrap();
    }
    panic!("unresolved batch");
}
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

fn main(){
    let mut args = std::env::args().skip(1);
    let n:usize=args.next().unwrap().parse().unwrap();
    let reps:usize=args.next().unwrap().parse().unwrap();
    let mut seats=[Seat::default(),Seat::default()];
    let [a,b]=&mut seats;
    a.hand.push("Inside Information".into());
    b.library_top=["Island","Lightning Bolt","Gray Ogre","Serra Angel"].into_iter().cycle().take(n).map(String::from).collect();
    for seat in &mut seats {
        seat.add("Mountain",1);
        seat.hand.push("Lightning Bolt".into());
    }
    let root=build(&Recipe{state:"inside-information".into(),size:n,seats});
    let mut e=follow(&root,&[("cast",0)]);
    choose(&mut e,|a|matches!(a,Action::ChooseMode{mode,..} if *mode==n));
    let resolve=before_resolution(e,false);
    let mut probe=settle(follow(&resolve,&[("resolve",0)]));
    assert_eq!(probe.fixture_game_mut().state.zones.zone_objects(ZoneType::Exile, PlayerId(1)).len(),n);
    println!("{:?}",actions(&mut probe));
    println!("{:?}",probe.flat_mc_scores(4,1,23,4).unwrap());
    for a in 0..actions(&mut probe).len() {
        let mut env=probe.fork().unwrap();
        let view=env.step(a as i64).unwrap().0;
        println!("{a} {:?} {:?}", env.state_digest().unwrap(),actions(&mut env));
        println!("{}",view.to_json_with_history());
        println!("{:?}",view.continuation);
        for seat in 0..2 {
            let v=env.observation_for_player(seat).unwrap();
            println!("{}",v.to_json_with_history());
            println!("{:?}",v.continuation);
        }
    }
}
