source .lf/scratch/profile.sh
cd managym
for opts in '-p managym-engine --lib' '-p managym-cards --test n_r'; do
native cargo test $opts --no-run
measure cargo test $opts -- departed_sources_and_stack face_down_spell_reference outside_game_reference another_round --test-threads 2
done
