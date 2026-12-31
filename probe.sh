set -eu
f=managym/examples/mkm_profile.rs
trap 'rm -f "$f"' EXIT
echo '#![allow(unused)]' > "$f"
sed -n '1,3298p' managym/examples/bench_states.rs | sed '/allocator, benchmark_layers, benchmark_payments,/d; /benchmark_payments::prepare_kuruk/d' >> "$f"
cat >> "$f" <<'RUST'
fn main() {
    let name = std::env::args().nth(1).unwrap();
    let r = recipe(&name, 64);
    let tomik = name == "mkm-tomik";
    let label = if tomik {"last-attacker"} else {"resolution"};
    let (_, mut root) = checkpoints(&build(&r), &r).into_iter().find(|(l,_)| l==label).unwrap();
    let index = if tomik {actions(&mut root).iter().position(mkm::attack_ajani).unwrap()} else {nth_action(&mut root,"resolve",0).unwrap()};
    for i in 0..(if tomik {12000} else {6000}) {
        let mut e = root.fork().unwrap();
        black_box(e.step(index as i64).unwrap());
        if i==0 {println!("{:?}", e.state_digest().unwrap());}
    }
}
RUST
cargo build --manifest-path managym/Cargo.toml --release --example mkm_profile 
for k in mkm-tomik mkm-melek; do
sh .lf/scratch/profile.sh "$k" managym/target/release/examples/mkm_profile "$k"
done
