set -eu
p="$PWD/.lf/scratch/perf/measure"
b=managym/examples/bench_states
{
cat <<'RS'
use managym::{agent::{env::Env,action::{Action,ActionSpaceKind}},
state::{game_object::{PlayerId,PermanentId,Target},permanent::CounterKind,mana::Mana,player::{PlayerConfig,GameSetup,ManaPayment,ManaFloats},zone::ZoneType}};
use std::{collections::BTreeMap,time::Instant};
#[derive(Default)]
RS
sed -n '342,372p' "$b.rs" | grep -v '#\[serde'
echo '}'
sed -n '380,384p;1480,1536p' "$b.rs"
sed -n "1543,1549p" "$b.rs"
sed -n '1557,1638p' "$b.rs"
cat <<'RS'
    let g=env.fixture_game_mut();
    g.mana_payment[0]=ManaPayment::Auto;
    g.state.players[0].mana_pool.add(&Mana::parse("3RR"),None);
    for (i,p) in g.state.permanents.iter_mut().flatten().enumerate(){
        p.change_counters(CounterKind::Quest,i as i32+1);
    }
    env.scenario_refresh().unwrap();
    env
}
RS
sed -n '2055,2120p;2316,2337p' "$b.rs"
sed -n '108,117p;184,191p' "$b/msh.rs" | sed 's/pub(super) //'
sed -n '248,277p' "$b/cube_wheels.rs" | sed 's/pub(super) //;s/super::actions/actions/'
cat <<'RS'
fn main(){
    let mut args = std::env::args().skip(1);
    let n:usize=args.next().unwrap().parse().unwrap();
    let reps:usize=args.next().unwrap().parse().unwrap();
    let mut seats=[Seat::default(),Seat::default()];
    let [a,b]=&mut seats;
    a.hand.push("Plains".into());
    a.add("Craw Wurm",1);
    a.cycle(&["token.gremlin"],n);
    a.library_top=vec!["Forest".into();n];
    b.add("Mountain",1);
    b.hand.push("Lightning Bolt".into());
    a.hand.push("Waltz of Rage".into());
    let root=build(&Recipe{state:"waltz-deaths".into(),size:n,seats});
    let mut e=follow(&root,&[("cast",0)]);
    let wurm=permanent(&mut e,"Craw Wurm");
    choose(&mut e,|a|matches!(a,Action::ChooseTarget{target:Target::Permanent(p),..} if *p==wurm));
    let resolve=before_resolution(e,false);
    let mut probe=resolve.fork().unwrap();
    let path=resolution_path(&mut probe,|e|assert_eq!(e.action_count().unwrap(),n));
    assert_eq!(path.len(),2*n);
    assert_eq!(probe.action_count().unwrap(),n+2);
    let mut times=vec![0u128;2*n];
    for _ in 0..reps {
        let mut env=resolve.fork().unwrap();
        for (&i,t) in path.iter().zip(&mut times){
            let now=Instant::now();
            env.step(i).unwrap();
            *t+=now.elapsed().as_nanos();
        }
        let s=&env.fixture_game_mut().state;
        assert_eq!(s.zones.size(ZoneType::Exile,PlayerId(0)),n);
        assert_eq!(s.cast_permissions.grants.len(),n);
    }
    println!("N={n} path={path:?} ns={:?}",times.into_iter().map(|t|t/reps as u128).collect::<Vec<_>>());
}
RS
} > "$p/waltz.rs"
d=managym/target/release/deps
rustc --edition 2021 -O -L dependency="$d" --extern managym="$d/libmanagym.rlib" "$p/waltz.rs" -o "$p/waltz"
