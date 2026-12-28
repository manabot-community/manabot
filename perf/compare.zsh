set -e
p=../.lf/scratch/perf
b=target/release/examples/bench_states
function native_run { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@" }
function build_states { native_run cargo build --locked --release --features benchmark --example bench_states }
function measure_states { local output=$1; shift; native_run "$b" "$@" --layers actions,step:choice,step:resolve,characteristics,observe,triggers > "$p/new-$output.jsonl"; tail -1 "$p/new-$output.jsonl"; }
build_states
for mode in '' --allocations; do
  out=states; if [[ -n $mode ]]; then out=alloc; fi
  measure_states $out marvin-donors marvin-dependencies niko-shards rip-powers analyst-dread --sizes 4,8,16 ${mode}
  native_run "$b" marvin-donors marvin-dependencies --sizes 4,8,16,32,64 --layers characteristics ${mode} > "$p/new-restored-$out.jsonl"
done
measure_states marvin-donors marvin-donors marvin-dependencies --sizes 32,64
measure_states niko-shards niko-shards --sizes 32,64
measure_states analyst-dread analyst-dread --sizes 32
measure_states rip-powers rip-powers --sizes 10,30,50
native_run uv run --no-project --offline python - <<'PY'
import subprocess as sp
p='../.lf/scratch/perf/new-profile'
with open(p+'.log','w') as f:
 with sp.Popen(['target/release/examples/bench_states','marvin-dependencies','--sizes',','.join(map(str,range(48,65))),'--layers','characteristics'],stdout=f) as child:
    sp.run(['sample',str(child.pid),'3','1','-file',p+'.txt'])
    assert child.wait()==0
PY
recipe=examples/bench_states/dsk_survivors.rs
cmp "$recipe" "$p/original.rs"
trap 'cp "$p/original.rs" "$recipe"' EXIT
patch "$recipe" < "$p/hosts.patch"
build_states
for mode in '' --allocations; do
  native_run "$b" marvin-dependencies --sizes 1,2,3,4 --layers characteristics ${mode} > "$p/new-hosts${mode}.jsonl"
done
cp "$p/original.rs" "$recipe"
trap - EXIT
build_states
native_run cargo build --locked --release --example bench_steps --example bench_search
for name in bench_steps bench_search; do
 native_run /usr/bin/time -l target/release/examples/$name > "$p/new-$name.log" 2>&1
 grep 'instructions retired' "$p/new-$name.log" || true
done
