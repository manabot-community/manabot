set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=2 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
out=.lf/scratch
f=managym/examples/bench_states/mkm.rs
git diff --exit-code -- "$f"
cp "$f" "$out/recipe.rs"
trap 'cp "$out/recipe.rs" "$f"' EXIT
sed -i '' 's/Tomik, Wielder of Law/Mangara, the Diplomat/; /a.graveyard = vec!.*Opt/s/; 2 .* n/; 8/' "$f"
lock cargo run --release --manifest-path managym/Cargo.toml --features benchmark --example bench_states -- mkm-melek mkm-tomik --sizes 4,8,16,20,32,64 --layers actions,step:attack,step:cast,step:resolve,characteristics >$out/pass2-pair.jsonl
diff <(jq -c 'del(.ms)' $out/states-control.jsonl) <(jq -c 'del(.ms)' $out/pass2-pair.jsonl)
