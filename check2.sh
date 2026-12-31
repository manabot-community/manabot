set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=1 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
cd managym
lock rustfmt --edition 2021 src/flow/triggers.rs
lock cargo test -p managym-cards --test m --no-run
lock cargo test -p managym-cards --test m -- mkm::melek_ mkm::tomik_ mkm::voja_ m21::mangara_ --test-threads 2
lock cargo test -p managym-state --lib --no-run
lock cargo test -p managym-state --lib -- reads_cast_move --test-threads 2
