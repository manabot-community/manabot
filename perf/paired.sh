set -eu
for bench in steps search; do
    for side in head base; do
        prefix=
        if [ "$side" = base ]; then prefix=.lf/scratch/perf/base/; fi
        out=.lf/scratch/perf/$side-$bench
        /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache perl -e 'alarm 285; exec @ARGV' -- /usr/bin/time -l "${prefix}managym/target/release/examples/bench_$bench" >"$out" 2>&1
        grep -E 'digest|instructions retired|real ' "$out"
    done
done
