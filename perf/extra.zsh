set -e
p=../.lf/scratch/perf
b=target/release/examples/bench_states
function native_run { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@" }
function build_states { native_run cargo build --locked --release --features benchmark --example bench_states }
function measure_states { local output=$1; shift; native_run "$b" "$@" --layers actions,step:choice,step:resolve,characteristics,observe > "$p/new-$output.jsonl"; tail -1 "$p/new-$output.jsonl"; }
measure_states marvin-donors marvin-donors marvin-dependencies --sizes 32,64
measure_states niko-shards niko-shards --sizes 32,64
measure_states analyst-dread analyst-dread --sizes 32
measure_states rip-powers rip-powers --sizes 10,30,50
native_run uv run --no-project --offline python - <<'PY'
import subprocess as sp
p='../.lf/scratch/perf/new-repeat'
with open(p+'.log','w') as f:
 with sp.Popen(['target/release/examples/bench_states','marvin-dependencies','--sizes',','.join(map(str,list(range(48,65))*8)),'--layers','characteristics'],stdout=f) as child:
    sp.run(['sample',str(child.pid),'3','1','-file',p+'.txt'])
    assert child.wait()==0
PY
