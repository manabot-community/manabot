set -eu
cd managym
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo test --locked -p managym-engine --lib -- counter stun replacing_a_printed_trigger trigger_filter_tracks_conditions_inside_static_grants two_triggers_granted_by_one_effect zero_loyalty_exemption_follows_layers --test-threads 2 --quiet
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo test --locked -p managym-cards --test d_g dsk::overlord_of_the_balemurk -- --test-threads 2
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo test --locked --features benchmark --example bench_states staples_reach_their_choices -- --test-threads 2
