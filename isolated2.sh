set -eu
lock() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env RUSTC_WRAPPER=sccache CARGO_BUILD_JOBS=2 perl -e 'alarm 285; exec @ARGV' -- "$@"
}
lock /usr/bin/time -l .lf/scratch/pass2-states-bin mkm-tomik --sizes 4,8,16,32,64 --layers actions,step:attack,step:cast,step:resolve,characteristics >.lf/scratch/pass2-isolated.jsonl
