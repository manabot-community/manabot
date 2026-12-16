set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
d=.lf/scratch/perf/implement
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo build --locked --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
cp managym/target/release/examples/bench_{steps,search} "$d/head/"
sh "$d/fixture.sh"
mv "$d/impending" "$d/head/"
sh "$d/boundary.sh" head
cd "$d"
for bench in impending boundary bench_steps bench_search; do
    for rev in base head; do
        /usr/bin/time -l "$rev/$bench" >"$rev/$bench.jsonl" 2>"$rev/$bench.time"
        tail -2 "$rev/$bench.jsonl" | cut -c 1-120
        grep -E 'retired|real|resident set' "$rev/$bench.time"
    done
done
