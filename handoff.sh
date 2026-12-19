set -e
cd managym
locked() {
 /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"
}
check() {
 echo "cargo test $*"
 locked cargo test "$@" --no-run
 locked perl -e 'alarm 285; exec @ARGV' -- cargo test "$@" -- --test-threads 2
}
check -p managym-engine --lib graveyard_order
check -p managym-engine --lib state_edit
check -p managym-cards --test m shallow_grave
check -p managym-cards --lib printings::
check -p managym-cards --test catalog --test observability
locked cargo test -p managym --test rules_tests --no-run
locked perl -e 'alarm 285; exec @ARGV' -- cargo test -p managym --test rules_tests -- oracle_rulings mechanic_rulings cr_citations --nocapture --test-threads 2
check -p managym --test conformance_tests
