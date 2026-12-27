use managym::{agent::{env::Env,action::Action},cards::content_pack::{default_content_pack, DefinitionKind},state::{game_object::{PermanentId,AttachmentTarget},card::PrintedCharacteristics,player::{GameSetup,PlayerConfig,ManaPayment},mana::Mana}}; use std::{collections::BTreeMap,time::Instant};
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
    let mut env = Env::new(7, true, false);
    env.reset(setup).unwrap();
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
} prepare(recipe,&mut env);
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
fn distinct_cards(
    size: usize,
    matches: impl Fn(&PrintedCharacteristics) -> bool,
) -> Vec<String> {
    let cards: Vec<_> = default_content_pack()
        .rows()
        .map(|(_, row)| row)
        .filter(|row| {
            row.kind == DefinitionKind::Card && !row.fixture && matches(&row.definition.printed)
        })
        .take(size)
        .map(|row| row.definition.name.to_string())
        .collect();
    assert_eq!(cards.len(), size);
    cards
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
fn seats(name: &str, n: usize, [a, b]: &mut [Seat; 2]) {
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Plains".into());
    match name {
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
        _ => unreachable!(),
    }
}
fn prepare(r: &Recipe, e: &mut Env) {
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
        _ => unreachable!(),
    };
    let g = e.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse(mana), None);
}
fn main(){
let mut args=std::env::args().skip(1);
let n=args.next().unwrap().parse::<usize>().unwrap();
let reps=args.next().unwrap().parse::<usize>().unwrap();
let mut r=Recipe{state:"woe-yenna".into(),size:n,seats:Default::default()};
seats(&r.state,n,&mut r.seats);
let mut root=build(&r);
let idx=actions(&mut root).iter().position(|a|matches!(a,Action::ActivateAbility{..})).unwrap();
let mut times=Vec::new();
for _ in 0..reps{
let mut e=root.fork().unwrap();
let t=Instant::now();
e.step(idx as i64).unwrap();
times.push(t.elapsed().as_nanos());
assert_eq!(e.action_count().unwrap(),n);
}
times.sort_unstable();
println!("{n} {reps} {}ns",times[reps/2]);
}
