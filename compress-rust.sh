set -eu
cd managym
locked_native() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"
}
check_target() {
  name="$1"
  shift
  echo "---- $name"
  log="../.lf/scratch/compress-$name.log"
  locked_native perl -e 'alarm 285; exec @ARGV' -- cargo test "$@" >"$log" 2>&1 || { tail -55 "$log"; exit 1; }
  grep 'test result:' "$log"
}
locked_native cargo test --no-run -p managym-cards --test a_c --test d_g --test m --test s_z --test catalog --test observability
check_target focused -p managym-cards --test a_c --test d_g --test m --test s_z -- --test-threads 2 bro::bitter_reunion cmr::courts:: dsk::overlord_of_the_ eld::fires_of_invention mat::calix_ thb::aphemia
check_target catalog -p managym-cards --test catalog --test observability -- --test-threads 2
locked_native cargo test --no-run -p managym --test conformance_tests --test rules_tests
check_target rules -p managym --test rules_tests -- --test-threads 2 oracle_rulings mechanic_rulings cr_citations
check_target conformance -p managym --test conformance_tests -- --test-threads 2
locked_native cargo test --no-run -p managym-cards --lib
check_target printings -p managym-cards --lib printings:: -- --test-threads 2
locked_native cargo test --no-run -p managym-engine --lib
check_target state -p managym-engine --lib state_edit -- --test-threads 2
