for shape in block-tax block-free tithes calamity akul felidar breeches jumper bonny; do
  file=.lf/scratch/smoke-$shape
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache perl -e 'alarm 90; exec @ARGV' -- managym/target/release/examples/bench_states --sizes 4,8,16 --layers observe otj-$shape >"$file" 2>&1 || { echo "$shape failed"; tail -4 "$file" | cut -c1-400; continue; }
  echo "$shape passed"
done
