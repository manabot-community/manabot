set -eu
d="$PWD/.lf/scratch/perf/implement"
f=managym/examples/bench_states
{
cat <<'RS'
#![allow(dead_code)]
use managym::{agent::{action::{Action,ActionSpaceKind},env::Env}, flow::turn::StepKind, state::{game_object::{PlayerId,PermanentId},permanent::CounterKind,player::{GameSetup,ManaFloats,PlayerConfig},zone::ZoneType}};
use std::collections::BTreeMap;
RS
sed -n '177,196p;329,350p;366,372p;1375,1495p' "$f.rs" | sed -e 's/, Serialize//g' -e '/#\[serde/d'
echo '    }
    standard_staples::prepare(recipe, &mut env);
    env.scenario_refresh().unwrap();
    env
}'
sed -n '1917,1982p;2177,2251p' "$f.rs"
echo 'mod msh {use super::*;'
sed -n '108,117p;184,191p' "$f/msh.rs"
echo '} mod msh_connive {use super::*;use super::msh::choose;'
sed -n '173,186p' "$f/msh_connive.rs"
echo '} mod crucible {use super::*;'
sed -n '263,270p' "$f/crucible.rs"
echo '} mod standard_staples {'
sed '/^#\[test\]/,$d' "$f/standard_staples.rs"
echo '}'
cat <<'RS'
fn main() {
    println!("TrackedState {} bytes",std::mem::size_of::<managym::flow::game::TrackedState>());
    let mut r = Recipe {state:"impending-overlords".into(),size:16,seats:Default::default()};
    standard_staples::seats(&r.state,r.size,&mut r.seats);
    let mut points=standard_staples::checkpoints(&build(&r),&r);
    let (label,mut e)=points.pop().unwrap();
    assert_eq!(label,"last-response");
    let index=first_action(&mut e,"choice").unwrap();
    let start=std::time::Instant::now();
    let mut resolved=0;
    for _ in 0..4096 {
        let mut env=e.fork().unwrap();
        env.step(index as i64).unwrap();
        let count=env.fixture_game_mut().state.permanents.iter().flatten()
            .filter(|p| p.counter_count(CounterKind::Time)==4).count();
        assert_eq!(count,r.size);
        resolved+=count;
    }
    println!("{} removals, {} us/step including fork and check",resolved,start.elapsed().as_micros()/4096);
}
RS
} > "$d/impending.rs"
deps=managym/target/release/deps
/usr/bin/lockf -k /tmp/manabot-native-build.lock rustc --edition 2021 -O -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" "$d/impending.rs" -o "$d/impending"
