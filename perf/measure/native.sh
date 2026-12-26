set -eu
p="$PWD/.lf/scratch/perf/measure"
native() { /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"; }
debug_test() {
  native cargo test --locked --manifest-path managym/Cargo.toml --no-run "$@"
  native perl -e 'alarm 285; exec @ARGV' -- cargo test --locked --manifest-path managym/Cargo.toml "$@" -- --test-threads 2
}

