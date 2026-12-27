set -eu
d=.lf/scratch/measure
b=managym/examples/bench_states
{
echo 'use managym::{agent::{env::Env,action::Action},cards::content_pack::{default_content_pack, DefinitionKind},state::{game_object::{PermanentId,AttachmentTarget},card::PrintedCharacteristics,player::{GameSetup,PlayerConfig,ManaPayment},mana::Mana}}; use std::{collections::BTreeMap,time::Instant};'
sed -n '341,362p;378,384p;1480,1508p;1532,1533p;1543,1549p;1561,1568p' $b.rs | sed 's/, Serialize//; /#\[serde/d'
echo '} prepare(recipe,&mut env);'
sed -n '2056,2065p' $b.rs
sed -n '40,55p' $b/hob.rs
sed -n '/fn permanent(/,/^}/p' $b/msh.rs
sed -n '/fn seats(/,/^}/p; /fn prepare(/,/^}/p' $b/woe_roles.rs | sed '/"woe-sewer" => {/,/^        }/d; /"woe-will" => {/,/^        }/d; /"woe-talion" => {/,/^        }/d; /"woe-colony" => {/,/^        }/d'
cat <<'RS'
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
RS
} | sed 's/pub(super) //g' >$d/probe.rs
p=managym/target/release/deps
rustc --edition 2021 -O -Awarnings -L dependency=$p --extern managym=$p/libmanagym.rlib $d/probe.rs -o $d/probe
