set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=2 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
for exe in .lf/scratch/pass1-profile managym/target/release/examples/mkm_profile; do
  lock /usr/bin/time -l "$exe" mkm-tomik 2>&1 | grep -E 'instructions retired|^"|real '
done
