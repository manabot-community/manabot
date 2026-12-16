#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
name=$out/$1
duration=$2
shift 2
"$@" > "$name.profile.out" &
job=$!
/usr/bin/sample "$job" "$duration" 1 -mayDie -file "$name.sample" >/dev/null || { wait "$job"; exit 1; }
wait "$job"
tail -1 "$name.profile.out"
