set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=1 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
cd managym
lock cargo test -p managym-cards --test m --test tdm --no-run
lock cargo test -p managym-cards --test m --test tdm -- mkm::melek_ mkm::tomik_ m21::mangara_ harmonize_reads_power_after_the_spell_leaves_the_graveyard --test-threads 2
lock cargo fmt --all -- --check
