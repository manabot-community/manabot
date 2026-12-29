source .lf/scratch/profile.sh
native cargo build --release --example bench_steps --example bench_search --manifest-path managym/Cargo.toml
for name in steps search; do
measure "$b/bench_$name" >"$d/live.$name" 2>&1
done
cd "$d"
uv run --no-project --offline python compare-ordinary.py
