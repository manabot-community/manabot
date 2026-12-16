#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
tmp=$(cat "$out/temp")
for side in "$@"; do
    case "$side" in
      base*) bins=$tmp/managym/target/release/examples ;;
      head*) bins=$PWD/managym/target/release/examples ;;
    esac
    for bench in bench_steps bench_search; do
      name="$out/$side-$bench"
      /usr/bin/time -l "$bins/$bench" > "$name.out" 2>"$name.time"
      tail -1 "$name.out"
      grep -E 'real|instructions' "$name.time"
    done
done
