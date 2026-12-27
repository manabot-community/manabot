set -eu
d=.lf/scratch/measure
locked() { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"; }
locked sh $d/probe.sh
for n in 4 8 16 32 64; do locked $d/probe $n 300; done | tee $d/opt-scaling
locked sh $d/opt-profile.sh
for b in bench_steps bench_search; do
locked /usr/bin/time -l managym/target/release/examples/$b >$d/opt-$b.log 2>&1
done
sed "s/'base','head'/'head','opt'/" $d/report.py >$d/opt-report.py
uv run --no-sync python $d/opt-report.py
locked cargo run --jobs 1 --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe woe-sewer woe-yenna woe-will woe-talion woe-colony >$d/opt-states.jsonl
locked managym/target/release/examples/bench_states --sizes 4,8,16,32 --layers actions,step woe-yenna woe-will >$d/opt-extended.jsonl
for f in states extended; do tail -1 $d/opt-$f.jsonl; done
