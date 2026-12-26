. .lf/scratch/perf/measure/native.sh
set -- -p managym-cards --test d_g --test h_l --test fdn --test hob
native cargo test --locked --manifest-path managym/Cargo.toml --no-run "$@"
native perl -e 'alarm 285; exec @ARGV' -- cargo test --locked --manifest-path managym/Cargo.toml "$@" -- --test-threads 2 inside_information waltz_of_rage walk_in_closet_land_play_keeps_its_timing overlapping_grants_price_each_cast_in_both_orders loot_adds_a_land_play_on_top_of_rites_of_flourishing morph_is_castable_face_down_without_the_printed_colors fastbond_counts_plays_under_other_allowances_in_either_order fastbond_does_not_grant_new_zones_or_timing
