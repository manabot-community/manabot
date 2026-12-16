use managym::{
    agent::{action::{Action,ActionSpaceKind},env::Env},
    state::{game_object::PlayerId,player::{GameSetup,PlayerConfig,ManaPayment},mana::Mana,zone::ZoneType},
};
use std::{collections::BTreeMap,time::Instant};
fn actions(env:&mut Env)->Vec<Action>{env.fixture_game_mut().action_space().unwrap().actions.clone()}
fn choose(env:&mut Env, test:impl Fn(&Action)->bool) {
    let i=actions(env).iter().position(test).unwrap();
    env.step(i as i64).unwrap();
}
fn first_action(env:&mut Env,_:&str)->Option<usize>{
    actions(env).iter().position(|a|matches!(a,Action::PassPriority{..}))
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
fn cast(env: &mut Env, name: &str) {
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
fn main(){
    let mut args=std::env::args().skip(1);
    let n: usize=args.next().unwrap().parse().unwrap();
    let trials:u64=args.next().unwrap().parse().unwrap();
    let ping="End the Festivities";
    let bolt="Lightning Bolt";
    let mut a=vec!["Ojer Axonil, Deepest Might"];
    a.extend(std::iter::repeat_n("Twinflame Tyrant",n));
    let seats=[(a,vec![ping,bolt]),(vec!["Mountain"],vec![bolt])];
    let players:Vec<_>=seats.iter().enumerate().map(|(i,(board,hand))|{
        let mut deck=BTreeMap::from([("Plains".into(),24)]);
        for &name in board.iter().chain(hand) {*deck.entry(name.to_string()).or_default()+=1;}
        PlayerConfig::new(format!("seat {i}"),deck)
    }).collect();
    let mut env=Env::new(7,true,false);
    env.reset(GameSetup::from(players)).unwrap();
    for _ in 0..2{choose(&mut env,|a|matches!(a,Action::ChooseMode{mode:0,..}));}
    for (i,(board,hand)) in seats.iter().enumerate(){
        env.scenario_clear_hand(i).unwrap();
        for name in board { env.scenario_force_battlefield(i,name,true).unwrap(); }
        for name in hand { env.scenario_force_card_in_hand(i,name).unwrap(); }
    }
    let g=env.fixture_game_mut();
    g.mana_payment[0]=ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse("RR"),None);
    for p in &mut g.state.players{p.life=1_000_000;}
    env.scenario_refresh().unwrap();
    cast(&mut env,ping);
    let mut order=before_resolution(env,false);
    choose(&mut order,|a|matches!(a,Action::PassPriority{..}));
    assert_eq!(order.action_space_kind(),Some(ActionSpaceKind::Modal));
    println!("order n={n} actions={} digest={:?}",order.action_count().unwrap(),order.state_digest().unwrap());
    let mut followup=order.fork().unwrap();
    followup.step(1).unwrap();
    assert_eq!(followup.action_space_kind(),Some(ActionSpaceKind::Modal));
    assert_eq!(followup.action_count().unwrap(),n);
    println!("after double n={n} digest={:?}",followup.state_digest().unwrap());
    let start=Instant::now();
    for _ in 0..trials{
        for i in 1..=n{
            let mut branch=order.fork().unwrap();
            std::hint::black_box(branch.step(i as i64).unwrap());
            assert_eq!(branch.action_space_kind(),Some(ActionSpaceKind::Modal));
            assert_eq!(branch.action_count().unwrap(),n);
        }
    }
    println!("trials={trials} us per prompt={:.4}",start.elapsed().as_secs_f64()*1e6/(trials*n as u64) as f64);
}
