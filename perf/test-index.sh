set -eu
p=.lf/scratch/perf
cp managym/target/release/examples/bench_states "$p/index"
for rev in before index index before before index; do
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 perl -e 'alarm 285; exec @ARGV' -- "$p/$rev" --sizes 4,8,16,32,64 --layers step:resolve,step:choice,observe otj-carnage ray-stun >> "$p/$rev.times"
done
for rev in before index; do
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 perl -e 'alarm 285; exec @ARGV' -- "$p/$rev" --sizes 4,8,16,32,64 --layers step:resolve,step:choice,observe otj-carnage ray-stun --allocations > "$p/$rev.alloc"
done
