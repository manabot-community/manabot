set -eu
export RAYON_NUM_THREADS=1
for rev in base separate; do
  "$rev/boundary" >"$rev/boundary.profile.out" &
  pid=$!
  /usr/bin/sample "$pid" 2 1 -file "$rev/boundary.sample" || { wait "$pid"; exit 1; }
  wait "$pid"
  tail -1 "$rev/boundary.profile.out"
  grep -E 'Env::step|evaluate_board|check_state_based_actions|trigger_index|flow::layers::Eval.*condition|invalidate|StateReads' "$rev/boundary.sample" | cut -c 1-145 | head -16
done
