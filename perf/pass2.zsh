set -e
p=../.lf/scratch/perf
b=target/release/examples/bench_states
function native_run { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@" }
function build_states { native_run cargo build --locked --release --features benchmark --example bench_states }
function measure_states { local output=$1; shift; native_run "$b" "$@" --layers actions,step:choice,step:resolve,characteristics,observe,triggers > "$p/pass2-$output.jsonl"; tail -1 "$p/pass2-$output.jsonl"; }
build_states
for mode in '' --allocations; do
  out=states; if [[ -n $mode ]]; then out=alloc; fi
  measure_states $out marvin-donors marvin-dependencies niko-shards rip-powers analyst-dread --sizes 4,8,16 ${mode}
  native_run "$b" marvin-donors marvin-dependencies --sizes 4,8,16,32,64 --layers characteristics ${mode} > "$p/pass2-restored-$out.jsonl"
done
recipe=examples/bench_states/dsk_survivors.rs
cmp "$recipe" "$p/original.rs"
trap 'cp "$p/original.rs" "$recipe"' EXIT
patch "$recipe" < "$p/hosts.patch"
build_states
for mode in '' --allocations; do
  native_run "$b" marvin-dependencies --sizes 1,2,3,4 --layers characteristics ${mode} > "$p/pass2-hosts${mode}.jsonl"
done
cp "$p/original.rs" "$recipe"
trap - EXIT
build_states
native_run cargo build --locked --release --example bench_steps --example bench_search
for name in bench_steps bench_search; do
 native_run /usr/bin/time -l target/release/examples/$name > "$p/pass2-$name.log" 2>&1
 grep 'instructions retired' "$p/pass2-$name.log" || true
done
