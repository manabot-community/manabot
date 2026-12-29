from pathlib import Path
p=Path('managym/examples/bench_states/mkm.rs')
s=p.read_text()
def insert(key,code):
 global s
 assert key in s
 s=s.replace(key,key+'\n'+code,1)
insert('pub(super) const STATES: &[State] = &[','''    State::new("mkm-incinerator", "Incinerator of the Guilty chooses evidence X from N Gray Ogres"),
    State::new("mkm-izoni", "Izoni sacrifices four of N distinguishable Soldiers"),
    State::new("mkm-glint", "Glint Weaver divides three counters among creatures beside N Ogres"),
    State::new("mkm-codebreaker", "N disguised Codebreakers, N more in hand, N Maskmaker discounts and N graveyard instants"),
    State::new("mkm-scapegoat", "Song of Totentanz makes N Rats beside a suspected Frantic Scapegoat"),''')
insert('    match name {','''        "mkm-incinerator" => {
            a.add("Incinerator of the Guilty", 1);
            a.graveyard = vec!["Gray Ogre".into(); n];
        }
        "mkm-izoni" => {
            a.add("Izoni, Center of the Web", 1);
            a.cycle(&["token.soldier"], n);
        }
        "mkm-glint" => {
            a.hand.push("Glint Weaver".into());
            a.add("Gray Ogre", n);
        }
        "mkm-codebreaker" => {
            a.add("Goblin Maskmaker", 1);
            a.add("Karlov Watchdog", 1);
            a.hand = vec!["Fugitive Codebreaker".into(); 2*n];
            a.graveyard = vec!["Lightning Bolt".into(); n];
        }
        "mkm-scapegoat" => {
            a.hand = vec!["Frantic Scapegoat".into(), "Song of Totentanz".into()];
        }''')
insert('    let pool = match r.state.as_str() {','''        "mkm-glint" => "5GG",
        "mkm-izoni" => {
            let state = &mut *g.state;
            for (i,p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Soldier Token" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
                }
            }
            return;
        }
        "mkm-codebreaker" => &format!("{}RR", 3*r.size+5),
        "mkm-scapegoat" => &format!("{}RR", r.size),''')
insert('    let n = r.size;\n    match r.state.as_str() {','''        "mkm-incinerator" => {
            let attack = combat(root, false).unwrap();
            let mut x = advance_to(follow(&attack, &[("attack", 0)]), ActionSpaceKind::Modal);
            assert_eq!(actions(&mut x).len(), 3*n+1);
            rows.push(("x".into(), x.fork().unwrap()));
            choose(&mut x, |a| matches!(a, Action::ChooseMode {mode,..} if *mode == 3*n));
            rows.push(("evidence".into(), x));
        }
        "mkm-izoni" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            if n >= 4 {
                let mut e = follow(root, &[("activate", 0)]);
                for i in 0..4 {
                    if actions(&mut e).iter().all(|a| !matches!(a, Action::SelectCard {..})) {break;}
                    rows.push((format!("pick-{i}"), e.fork().unwrap()));
                    choose(&mut e, |a| matches!(a, Action::SelectCard {..}));
                }
            }
        }
        "mkm-glint" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            rows.push(("resolution".into(), cast.fork().unwrap()));
            let mut targets = advance_to(cast, ActionSpaceKind::ChooseTarget);
            for i in 0..3.min(n+1) {
                rows.push((format!("target-{i}"), targets.fork().unwrap()));
                choose(&mut targets, |a| matches!(a, Action::ChooseTarget {..}));
            }
        }
        "mkm-scapegoat" => {
            let goat = settle(follow(root, &[("cast", 0)]));
            let mut song = follow(&goat, &[("cast", 0)]);
            choose(&mut song, |a| matches!(a, Action::ChooseMode {mode,..} if *mode == n));
            let cast = before_resolution(song, false);
            rows.push(("resolution".into(), cast.fork().unwrap()));
            let mut pick = advance_to(cast, ActionSpaceKind::LookAndSelect);
            assert_eq!(actions(&mut pick).iter().filter(|a| matches!(a,Action::SelectCard{..})).count(), n);
            rows.push(("suspect".into(), pick));
        }''')
s=s.replace('"mkm-branch" | "mkm-disguise" | "mkm-dress-down" =>','"mkm-branch" | "mkm-disguise" | "mkm-dress-down" | "mkm-codebreaker" =>')
insert('            if r.state == "mkm-branch" {\n                // Keep both expiry classes available after the generic disguise payments.', '')
s=s.replace('            assert_eq!(\n                actions(&mut e)\n                    .iter()\n                    .filter(|a| matches!(a, Action::TurnFaceUp', '''            if r.state == "mkm-codebreaker" {
                use managym::state::{cost_modification::{CostModification, CostSubject}, predicate::CardPredicate};
                rows.push(("disguise".into(), e.fork().unwrap()));
                let discount = Modification::SpellCost(CostModification::reduce(
                    CostSubject::spells(CardPredicate::default().with(|p| p.face_down = true)), 1).into());
                for _ in 0..n {
                    e.fixture_game_mut().apply_continuous(None, PlayerId(0), [Affected::Player(PlayerId(0))], discount.clone(), EffectDuration::EndOfTurn);
                }
                e.scenario_refresh().unwrap();
            }
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::TurnFaceUp''')
p.write_text(s)
