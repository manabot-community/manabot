#[test]
fn graveyard_order_probe() {
 use crate::{agent::{heuristic::Heuristic,observation::Observation},decision_view::DecisionView,state::player::{GameSetup,DecklistMode},flow::decision::Decision};
 let runs:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/emrakul-exile-cast-replays.json")).unwrap();
 for (key,run) in runs.as_object().unwrap(){
 let players:Vec<PlayerConfig>=run["players"].as_array().unwrap().iter().map(|p|PlayerConfig::new(p["name"].as_str().unwrap(),serde_json::from_value(p["decklist"].clone()).unwrap()).with_sideboard(serde_json::from_value(p["sideboard"].clone()).unwrap()).submit_to_world()).collect();
 let mut setup=GameSetup::from(players);
 setup.decklists=DecklistMode::Closed;
 setup.closed_graveyard_order=false;
 let mut game=Game::new(setup,run["seed"].as_u64().unwrap(),true);
 for (i,slot) in run["actions"].as_array().unwrap().iter().enumerate(){
    if matches!(game.state.suspended_decision.as_ref().map(|s|&s.decision),Some(Decision::OrderGraveyard{..})){panic!("{key} graveyard at {i}");}
    if let Err(e)=game.step(slot.as_u64().unwrap() as usize){panic!("{key} stopped {i}: {e:?}");}
 }
 let obs=Observation::new(&game,[]);
 assert_eq!(obs.stack_objects.len(),1);assert_eq!(obs.stack_objects[0].spell.as_ref().unwrap().characteristics.name,"Emrakul, the Exigent Doom");println!("{key} endpoint {:?}", obs.stack_objects.iter().filter_map(|o|o.spell.as_ref().map(|s|&s.characteristics.name)).collect::<Vec<_>>());}
 let deck=BTreeMap::from([("Forest".into(),16),("Llanowar Elves".into(),8),("Runeclaw Bear".into(),8),("Giant Spider".into(),8)]);
 let mut setup=GameSetup::from(vec![PlayerConfig::new("A",deck.clone()),PlayerConfig::new("B",deck)]);
 setup.decklists=DecklistMode::Closed;
 let mut game=Game::new(setup,419,true);
 let mut bot=Heuristic::default();
 let mut prompts=0;
 for i in 0..1000 {
   if game.is_game_over(){println!("closed seed 419: {i} actions, {prompts} graveyard prompts");return;}
   if matches!(game.state.suspended_decision.as_ref().map(|s|&s.decision),Some(Decision::OrderGraveyard{..})){prompts+=1;}
   let view=DecisionView::try_from(Observation::new(&game,[])).unwrap();
   game.step(bot.select_action(&view,None).unwrap()).unwrap();
 }
 panic!("did not finish");
}
