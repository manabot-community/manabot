set -e
p=.lf/scratch/perf
d=.lf/scratch/perf/base-target/release/deps
for f in "$d"/libmanagym_engine-*.rlib; do
echo "$f"
rustc --edition 2021 "$p/size.rs" --extern "managym_engine=$f" -L "dependency=$d" -o "$p/size" && "$p/size"
done
