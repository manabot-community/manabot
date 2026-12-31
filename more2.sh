set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=1 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
cd managym
lock cargo test -p managym-cards --test m --test a_c --test fra --test s_z --no-run
lock cargo test -p managym-cards --test m --test a_c --test fra --test s_z -- mkc::two_attackers mkc::a_second_attack c18::coveted_jewel::only_an_unblocked c18::coveted_jewel::planeswalker_attack c18::coveted_jewel::controllers_own fra::yuriko_locks spm::spinneret_ --test-threads 2
lock cargo fmt --all -- --check
